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
    defs::{EfiHandle, EfiSystemTable, EFI_MEMORY_TYPE_LOADER_DATA},
    get_efi_entry,
    protocol::{simple_text_output::SimpleTextOutputProtocol, Protocol},
    EfiEntry, EfiGlobals,
};

/// Holds the global state needed for allocation and panic hooks.
enum Globals {
    Uninitialized,
    Initialized(EfiGlobals),
    Exited,
}

#[global_allocator]
static mut GLOBALS: Globals = Globals::Uninitialized;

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

unsafe impl GlobalAlloc for Globals {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let size = layout.size();
        let align = layout.align();
        // TODO(300168989): `EFI_BOOT_SERVICES.AllocatePool()` is only 8-byte aligned. Add support
        // for arbitrary alignment.
        // `AllocatePool()` can be slow for allocating large buffers. In this case,
        // `AllocatePages()` is recommended.
        assert_eq!(8usize.checked_rem(align).unwrap(), 0);
        self.allocate(size)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, _layout: Layout) {
        self.deallocate(ptr);
    }
}

/// Initializes the EFI Rust application.
///
/// # Arguments
/// * `image_handle`: the application's UEFI handle
/// * `systab_ptr`: the system table
///
/// # Returns
/// The resulting [EfiEntry] object.
///
/// # Panic
/// This function panics if called more than once.
///
/// Additionally, attempting to allocate heap memory either before calling this function or after
/// calling [efi::exit_boot_services] will trigger a panic.
///
/// # Safety
/// Applications must call this function before accessing any EFI APIs.
///
/// The provided arguments should be considered owned by the returned `EfiEntry` and dropped by
/// the caller upon executing this function.
pub unsafe fn initialize(image_handle: EfiHandle, systab_ptr: *const EfiSystemTable) -> EfiEntry {
    // SAFETY: EFI apps start single-threaded and caller is required to call this before using
    // any EFI APIs that might allow concurrency, so we have exclusive access to `GLOBALS` here.
    if unsafe { !matches!(GLOBALS, Globals::Uninitialized) } {
        panic!("EFI app initialize() must only be called once");
    }

    // SAFETY: caller is required to pass ownership of input arguments to us, and we pass them
    // in here without holding onto them.
    let mut entry = unsafe { get_efi_entry(image_handle, systab_ptr) };

    let efi_globals = entry
        .take_globals(
            // SAFETY: `take_globals()` guarantees that this will only be called after exiting boot
            // services when the app is again single-threaded, so we have exclusive access here.
            || unsafe { GLOBALS.exit() },
        )
        // We just created `entry` so we know the globals haven't been taken yet, so this will
        // always succeed.
        .unwrap();

    // SAFETY: EFI apps start single-threaded and caller is required to call this before using
    // any EFI APIs that might allow concurrency, so we have exclusive access to `GLOBALS` here.
    unsafe { GLOBALS = Globals::Initialized(efi_globals) };

    entry
}

/// API for allocating raw memory via EFI_BOOT_SERVICES
pub fn efi_malloc(size: usize) -> *mut u8 {
    // SAFETY: `GLOBALS` is only modified in [initialize] when the environment is single-threaded,
    // so a read-only usage here is safe.
    unsafe { GLOBALS.allocate(size) }
}

/// API for deallocating raw memory previously allocated by `efi_malloc()`. Passing invalid
/// pointer will cause the function to panic.
pub fn efi_free(ptr: *mut u8) {
    // SAFETY: `GLOBALS` is only modified in [initialize] when the environment is single-threaded,
    // so a read-only usage here is safe.
    unsafe { GLOBALS.deallocate(ptr) }
}

/// Provides a builtin panic handler.
/// In the long term, to improve flexibility, consider allowing application to install a custom
/// handler into `EfiEntry` to be called here.
pub fn panic(panic: &PanicInfo) -> ! {
    // SAFETY: `GLOBALS` is only modified in [initialize] when the environment is single-threaded,
    // so a read-only usage here is safe. The safety requirements of [efi::EventNotify::new] also
    // ensure that there are no concurrent writes to the console.
    if let Some(mut con_out) = unsafe { GLOBALS.get_con_out() } {
        let _ = write!(con_out, "Panics! {}\r\n", panic);
    }
    loop {}
}

#[panic_handler]
fn handle_panic(p_info: &PanicInfo) -> ! {
    panic(p_info)
}
