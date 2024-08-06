// Copyright 2024, The Android Open Source Project
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! Additional utilities around libefi to install hooks for a full EFI application.
//!
//! This library provides `#[global_allocator]` and `#[panic_handler]` hooks to route Rust
//! allocation and panic calls through the appropriate UEFI APIs. Applications should set up
//! the hooks by calling [initialize] shortly after entering EFI main.
//!
//! Typically users will want to bring this library in for the full application build but omit it
//! for tests, since e.g. the included `#[global_allocator]` will likely either conflict with the
//! std definitions at compile-time or cause tests to panic at runtime.

#![no_std]

use core::{
    alloc::{GlobalAlloc, Layout},
    fmt::Write,
    mem::replace,
    panic::PanicInfo,
    ptr::null_mut,
};
use efi::{
    get_efi_entry,
    protocol::{simple_text_output::SimpleTextOutputProtocol, Protocol},
    EfiEntry, EfiGlobals,
};
use efi_types::{EfiHandle, EfiSystemTable, EFI_MEMORY_TYPE_LOADER_DATA};
use spin::RwLock;

/// Holds the global state needed for allocation and panic hooks.
enum Globals {
    Uninitialized,
    Initialized(EfiGlobals),
    Exited,
}

impl Globals {
    /// Returns a reference to the [EfiGlobals] if it exists, `None` otherwise.
    fn get_efi_globals(&self) -> Option<&EfiGlobals> {
        match self {
            Globals::Initialized(ref globals) => Some(globals),
            _ => None,
        }
    }

    /// Allocate memory via EFI_BOOT_SERVICES.
    fn allocate(&self, size: usize) -> *mut u8 {
        match self.get_efi_globals().unwrap().allocate_pool(EFI_MEMORY_TYPE_LOADER_DATA, size) {
            Ok(p) => p as *mut _,
            _ => null_mut(),
        }
    }

    /// Deallocate memory previously allocated by `Self::allocate()`. Passing invalid pointer will
    /// cause the method to panic.
    fn deallocate(&self, ptr: *mut u8) {
        match self.get_efi_globals() {
            Some(ref globals) => {
                globals.free_pool(ptr as *mut _).unwrap();
            }
            // After EFI_BOOT_SERVICES.ExitBootServices(), all allocated memory is considered
            // leaked and under full ownership of subsequent OS loader code.
            _ => {}
        }
    }

    /// Returns `EFI_SYSTEM_TABLE.ConOut` or `None` if it isn't registered.
    fn get_con_out(&self) -> Option<Protocol<SimpleTextOutputProtocol>> {
        self.get_efi_globals().and_then(|globals| globals.con_out().ok())
    }

    /// Exits the global state, returning the underlying [EfiGlobals].
    ///
    /// If the globals were never initialized in the first place and there is no [EfiGlobals] this
    /// will panic.
    fn exit(&mut self) -> EfiGlobals {
        match replace(self, Globals::Exited) {
            Globals::Initialized(efi_globals) => efi_globals,
            _ => panic!("Cannot exit() un-initialized Globals"),
        }
    }
}

// SAFETY: in an EFI application, the only concurrency support is through Event notifications,
// accessible in our code only through the [efi::EventNotify] API. The API safety docs require users
// to adhere to the EFI concurrency model, which means that thread-safety of the underlying data
// will be enforced by the EFI implementation itself.
unsafe impl Send for Globals {}

// SAFETY: in an EFI application, the only concurrency support is through Event notifications,
// accessible in our code only through the [efi::EventNotify] API. The API safety docs require users
// to adhere to the EFI concurrency model, which means that thread-safety of the underlying data
// will be enforced by the EFI implementation itself.
unsafe impl Sync for Globals {}

/// Newtype pattern to wrap `RwLock<Globals>` so we can implement `GlobalAlloc` on it; we can't
/// implement it directly on `RwLock<Globals>` due to the orphan rule.
///
/// We use [RwLock] here for a few reasons:
/// * `Once` objects are not sufficient because we move from uninitialized -> initialized -> exited
///   but `Once` objects only support uninitialized -> initialized.
/// * there are cases where multiple readers may want to grab the globals simultaneously, e.g. if
///   the main application is allocating memory, then a higher-TPL interrupts and wants to write to
///   the console. It's up to the implementation to make sure this concurrent usage is safe; see
///   [efi::EventNotify].
///
/// However, note that we never actually want to spin, since EFI has no concept of priority
/// inversion; if a lower TPL grabs a lock and then a higher TPL attempts to spin on it, we will
/// deadlock.
struct LockingGlobals(RwLock<Globals>);

#[global_allocator]
static GLOBALS: LockingGlobals = LockingGlobals(RwLock::new(Globals::Uninitialized));

// SAFETY:
// * our implementation is panic-free
// * layout calculations are correct for EFI backend
// * we do not rely on allocations actually happening
unsafe impl GlobalAlloc for LockingGlobals {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let size = layout.size();
        let align = layout.align();
        // TODO(300168989): `EFI_BOOT_SERVICES.AllocatePool()` is only 8-byte aligned. Add support
        // for arbitrary alignment.
        // `AllocatePool()` can be slow for allocating large buffers. In this case,
        // `AllocatePages()` is recommended.
        if 8usize.checked_rem(align) != Some(0) {
            return null_mut();
        }
        // Our `RwLock` is only write-locked during single-threaded initialization and teardown,
        // so this should always succeed.
        match self.0.try_read() {
            Some(globals) => globals.allocate(size),
            None => null_mut(),
        }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, _layout: Layout) {
        // Our `RwLock` is only write-locked during single-threaded initialization and teardown,
        // so this should always succeed. If for some reason it doesn't, there's nothing we can do,
        // we just have to silently leak the memory.
        if let Some(globals) = self.0.try_read() {
            globals.deallocate(ptr);
        }
    }
}

/// Initializes the EFI Rust application.
///
/// This configures the Rust global hooks to use the UEFI APIs:
/// * heap allocation will use the UEFI Boot Services allocation functions
/// * panic handling will log panic information to the UEFI console output
///
/// The hooks will be available from when this function returns until [efi::exit_boot_services] is
/// called. Outside of this window:
/// * heap allocations will panic
/// * heap deallocations will be no-ops (any leaked heap memory will be reclaimed after OS jump)
/// * panics will not log anything
///
/// # Arguments
/// * `image_handle`: the application's UEFI handle
/// * `systab_ptr`: the system table
///
/// # Returns
/// The resulting [EfiEntry] object.
///
/// # Panic
/// This function panics if called more than once, or if called while concurrently trying to use
/// any of the global hook functionality. Expected usage is to call this once immediately upon
/// entering EFI main, which will always succeed.
///
/// # Safety
/// * `image_handle` and `systab_ptr` must be valid and adhere to the UEFI specification.
/// * This should be treated as passing exclusive ownership of `image_handle` and `systab_ptr`, so
///   the caller should not retain a copy of either argument.
pub unsafe fn initialize(image_handle: EfiHandle, systab_ptr: *const EfiSystemTable) -> EfiEntry {
    // EFI apps start single-threaded so we should have exclusive access to `GLOBALS` here.
    let mut globals = GLOBALS.0.try_write().unwrap();

    if !matches!(*globals, Globals::Uninitialized) {
        // Drop our write lock so the panic handler can try to print the error to the console.
        drop(globals);
        panic!("EFI app initialize() must only be called once");
    }

    // SAFETY:
    // * caller is required to provide valid `image_handle` and `systab_ptr`
    // * caller is required to pass ownership of args to us, and we pass it on without retaining
    //   any copies.
    let mut entry = unsafe { get_efi_entry(image_handle, systab_ptr) };

    *globals = Globals::Initialized(
        entry
            .take_globals(
                // `take_globals()` guarantees that this will only be called after exiting boot
                // services when the app is again single-threaded, so we have exclusive access here.
                || GLOBALS.0.try_write().unwrap().exit(),
            )
            // We just created `entry` so we know the globals haven't been taken yet, so this will
            // always succeed.
            .unwrap(),
    );

    entry
}

/// Provides a builtin panic handler.
/// In the long term, to improve flexibility, consider allowing application to install a custom
/// handler into `EfiEntry` to be called here.
#[panic_handler]
fn handle_panic(p_info: &PanicInfo) -> ! {
    // Try to log to the console if we can, but there are some cases where we might not be able to
    // (e.g. before initializing the global handlers or after exiting boot services), in which case
    // we have no access to the console so just have to panic silently.
    if let Some(globals) = GLOBALS.0.try_read() {
        if let Some(mut con_out) = globals.get_con_out() {
            let _ = write!(con_out, "Panic! {}\r\n", p_info);
        }
    }

    // TODO: reboot here instead of spinning forever, the A/B slot logic might eventually be able to
    // self-recover back to a working boot flow if we keep trying. And even if not, a boot loop is
    // probably better than just hanging.
    loop {}
}
