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

//! EFI specific libc implementations exposed to use in 3d party code.
//! Defined inside of libefi (not GBL libc) to easily make sure it's only
//! included with EFI runtime.

#![cfg(not(test))]

use crate::{efi_free, efi_malloc};

use core::ffi::c_void;

/// void *malloc(size_t size)
///
/// Used by:
/// * libufdt libufdt_sysdeps_vendor.c
///
/// # Safety:
///
/// * `return value` pointing buffer must be used within provided `size`
#[no_mangle]
pub unsafe extern "C" fn malloc(size: usize) -> *mut c_void {
    // # Safety: `return value` pointing buffer is used within provided `size`
    unsafe { efi_malloc(size) as *mut c_void }
}

/// void free(void *ptr)
///
/// Used by:
/// * libufdt libufdt_sysdeps_vendor.c
///
/// # Safety
///
/// * `ptr` must be a non-null pointer allocated by `malloc` / `efi_malloc`
#[no_mangle]
pub unsafe extern "C" fn free(ptr: *mut c_void) {
    // SAFETY: `ptr` is a non-null pointer allocated by `malloc` / `efi_malloc`
    unsafe { efi_free(ptr as *mut u8) }
}
