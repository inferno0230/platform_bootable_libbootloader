// Copyright 2025, The Android Open Source Project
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

//! Routine for clearing memory containing confidential data, used by the open-dice library.

use core::ffi::c_void;
use core::ptr::write_volatile;
use core::sync::atomic;

// Reads the number of words in the smallest cache line of all the data caches and unified caches.
#[cfg(target_arch = "aarch64")]
#[inline]
fn min_dcache_line_size() -> usize {
    const DMINLINE_SHIFT: usize = 16;
    const DMINLINE_MASK: usize = 0xf;
    let mut ctr_el0: usize;
    // SAFETY: Reading a system register does not affect memory.
    unsafe {
        core::arch::asm!(
            "mrs {}, ctr_el0",
            out(reg) ctr_el0,
            options(nomem, nostack, preserves_flags),
        )
    }

    // DminLine: log2 of the number of words in the smallest cache line of all the data caches.
    let dminline = (ctr_el0 >> DMINLINE_SHIFT) & DMINLINE_MASK;
    1 << dminline
}

// Flush `size` bytes of data cache by virtual address.
#[cfg(target_arch = "aarch64")]
#[inline]
fn flush_region(start: usize, size: usize) {
    let line_size = min_dcache_line_size();
    let end = start + size;
    let start = start & !(line_size - 1);
    for line in (start..end).step_by(line_size) {
        // SAFETY: Clearing cache lines shouldn't have Rust-visible side effects.
        unsafe {
            core::arch::asm!(
                "dc cvau, {x}",
                x = in(reg) line,
                options(nomem, nostack, preserves_flags),
            );
        }
    }
}

#[cfg(not(target_arch = "aarch64"))]
fn flush_region(_start: usize, _size: usize) {
    unimplemented!("not supported");
}

/// Zeroes data over the provided address range & flushes data caches.
///
/// # Safety
///
/// The provided address and size must be to an address range that is valid for read and write
/// from a single allocation (e.g. stack array).
#[no_mangle]
unsafe extern "C" fn DiceClearMemory(_ctx: *mut c_void, size: usize, addr: *mut c_void) {
    for i in 0..size {
        // Safety: safe because the pointer is valid and because `ptr` is correctly aligned for `u8`
        unsafe {
            let ptr = (addr as *mut u8).add(i);
            write_volatile(ptr, 0u8);
        }
    }
    atomic::compiler_fence(atomic::Ordering::SeqCst);
    flush_region(addr as usize, size);
}
