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

//! This library provides implementation for allocation libc functions

#![no_std]

use libc_internal::{gbl_free, gbl_malloc};

use core::ffi::c_void;

/// void *malloc(size_t size)
///
/// # Safety
///
/// TODO: safety comments after logic approaval
#[no_mangle]
pub unsafe extern "C" fn malloc(size: usize) -> *mut c_void {
    // TODO: safety comments after logic approaval
    unsafe { gbl_malloc(size, 8) }
}

/// void free(void *ptr)
///
/// # Safety
///
/// * `ptr` must be allocated by `malloc` and guarantee enough memory for a preceding
///   `usize` value and payload.
#[no_mangle]
pub unsafe extern "C" fn free(ptr: *mut c_void) {
    // TODO: safety comments after logic approaval
    unsafe { gbl_free(ptr, 8) }
}
