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

//! This file provides one possible implementation of the sysdeps functions for libufdt.
//! Global allocator is required.

#![cfg_attr(not(test), no_std)]
// These are implementations of required C functions, see libufdt sysdeps for docs.
#![allow(missing_docs)]

use core::ffi::{c_char, c_int, c_ulong, c_void};
use libc::{
    gbl_free, gbl_malloc, memchr, memcmp, memcpy, memset, strchr, strcmp, strlen, strncmp, strtoul,
};

const DTO_MALLOC_ALIGNMENT: usize = 8;

#[no_mangle]
pub extern "C" fn dto_malloc(size: usize) -> *mut c_void {
    // SAFETY: libufdt calls are compatible with libc counterparts, alignment the same as
    // dto_free
    unsafe { gbl_malloc(size, DTO_MALLOC_ALIGNMENT) }
}

#[no_mangle]
pub extern "C" fn dto_free(ptr: *mut c_void) {
    // SAFETY: libufdt calls are compatible with libc counterparts, alignment the same as
    // dto_malloc_
    unsafe { gbl_free(ptr, DTO_MALLOC_ALIGNMENT) }
}

#[no_mangle]
pub extern "C" fn dto_memchr(ptr: *const c_void, ch: c_int, count: c_ulong) -> *mut c_void {
    // SAFETY: libufdt calls are compatible with libc counterparts
    unsafe { memchr(ptr, ch, count) }
}

#[no_mangle]
pub extern "C" fn dto_memcpy(dest: *mut c_void, src: *const c_void, n: usize) -> *mut c_void {
    // SAFETY: libufdt calls are compatible with libc counterparts
    unsafe { memcpy(dest, src, n) }
}

#[no_mangle]
pub extern "C" fn dto_memcmp(src1: *const c_void, src2: *const c_void, n: usize) -> c_int {
    // SAFETY: libufdt calls are compatible with libc counterparts
    unsafe { memcmp(src1, src2, n) }
}

#[no_mangle]
pub extern "C" fn dto_memset(dest: *mut c_void, c: c_int, n: usize) -> *mut c_void {
    // SAFETY: libufdt calls are compatible with libc counterparts
    unsafe { memset(dest, c, n) }
}

#[no_mangle]
pub extern "C" fn dto_strlen(s: *const c_char) -> usize {
    // SAFETY: libufdt calls are compatible with libc counterparts
    unsafe { strlen(s) }
}

#[no_mangle]
pub extern "C" fn dto_strcmp(s1: *const c_char, s2: *const c_char) -> c_int {
    // SAFETY: libufdt calls are compatible with libc counterparts
    unsafe { strcmp(s1, s2) }
}

#[no_mangle]
pub extern "C" fn dto_strncmp(s1: *const c_char, s2: *const c_char, n: usize) -> c_int {
    // SAFETY: libufdt calls are compatible with libc counterparts
    unsafe { strncmp(s1, s2, n) }
}

#[no_mangle]
pub extern "C" fn dto_strchr(ptr: *const c_char, ch: c_int) -> *mut c_char {
    // SAFETY: libufdt calls are compatible with libc counterparts
    unsafe { strchr(ptr, ch) }
}

#[no_mangle]
pub extern "C" fn dto_strtoul(
    s: *const c_char,
    endptr: *mut *const c_char,
    base: c_int,
) -> c_ulong {
    // SAFETY: libufdt calls are compatible with libc counterparts
    unsafe { strtoul(s, endptr, base) }
}
