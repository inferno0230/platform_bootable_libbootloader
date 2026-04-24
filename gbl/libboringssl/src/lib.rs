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

//! This file provides implementation of the sysdeps functions for boringssl.
//! Global allocator is required.

#![cfg_attr(not(test), no_std)]

use core::ffi::{c_char, c_int, c_uint, c_void};
use core::ptr;
use libc::{gbl_free, gbl_malloc, memcmp, memcpy, memset};

/// int CRYPTO_memcmp(const void *a, const void *b, size_t len);
///
/// Safety
///
/// `src1` and `src2` must each be non‑null and point to memory blocks of at least `n` bytes.
#[no_mangle]
pub unsafe extern "C" fn CRYPTO_memcmp(
    src1: *const c_void,
    src2: *const c_void,
    n: usize,
) -> c_int {
    // SAFETY: GBL libc implementation calls are compatible with libc counterparts
    unsafe { memcmp(src1, src2, n) }
}

/// void *OPENSSL_malloc(size_t size);
///
/// Safety
///
/// The caller must check for a null return to handle allocation failure.
#[no_mangle]
pub unsafe extern "C" fn OPENSSL_malloc(size: usize) -> *mut c_void {
    // SAFETY: GBL libc implementation calls are compatible with libc counterparts
    unsafe { gbl_malloc(size, 8) }
}

/// void OPENSSL_free(void *ptr);
///
/// Safety
///
/// `ptr` must either be null or have been returned by a prior call to `OPENSSL_malloc`
#[no_mangle]
pub unsafe extern "C" fn OPENSSL_free(ptr: *mut c_void) {
    // SAFETY: GBL libc implementation calls are compatible with libc counterparts
    unsafe { gbl_free(ptr, 8) }
}

/// void *OPENSSL_zalloc(size_t size);
///
/// Allocates and zeroes `size` bytes.
///
/// Safety
///
/// The caller must check for a null return to handle allocation failure.
#[no_mangle]
pub unsafe extern "C" fn OPENSSL_zalloc(size: usize) -> *mut c_void {
    // SAFETY: GBL libc implementation calls are compatible with libc counterparts
    unsafe {
        let ptr = gbl_malloc(size, 8);
        if !ptr.is_null() {
            memset(ptr, 0, size);
        }
        ptr
    }
}

/// void *OPENSSL_calloc(size_t num, size_t size);
///
/// Allocates and zeroes `num * size` bytes.
///
/// Safety
///
/// The caller must check for a null return to handle allocation failure.
#[no_mangle]
pub unsafe extern "C" fn OPENSSL_calloc(num: usize, size: usize) -> *mut c_void {
    // SAFETY: GBL libc implementation calls are compatible with libc counterparts
    unsafe {
        let Some(total) = num.checked_mul(size) else {
            return ptr::null_mut();
        };
        let ptr = gbl_malloc(total, 8);
        if !ptr.is_null() {
            memset(ptr, 0, total);
        }
        ptr
    }
}

/// void *OPENSSL_realloc(void *ptr, size_t new_size);
///
/// If `ptr` is null, behaves like `OPENSSL_malloc(new_size)`.
/// Otherwise, allocates a new block, copies the old data, and frees the old block.
///
/// Safety
///
/// `ptr` must be null or a pointer returned by `OPENSSL_malloc`/`OPENSSL_zalloc`/`OPENSSL_calloc`.
/// The caller must check for a null return to handle allocation failure.
#[no_mangle]
pub unsafe extern "C" fn OPENSSL_realloc(ptr: *mut c_void, new_size: usize) -> *mut c_void {
    if ptr.is_null() {
        // SAFETY: gbl_malloc is compatible with libc malloc; caller checks for null.
        return unsafe { gbl_malloc(new_size, 8) };
    }
    if new_size == 0 {
        // SAFETY: gbl_free is compatible with libc free; ptr is non-null and valid.
        unsafe { gbl_free(ptr, 8) };
        return ptr::null_mut();
    }
    // SAFETY: gbl_malloc is compatible with libc malloc; caller checks for null.
    let new_ptr = unsafe { gbl_malloc(new_size, 8) };
    if new_ptr.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: new_ptr is non-null and points to `new_size` writable bytes from gbl_malloc.
    // ptr is valid for at least `new_size` bytes (guaranteed by OPENSSL_realloc contract).
    // The old allocation stays valid until we free it below.
    unsafe {
        memcpy(new_ptr, ptr, new_size);
        gbl_free(ptr, 8);
    }
    new_ptr
}

/// void *OPENSSL_memdup(const void *data, size_t size);
///
/// Allocates a new block of `size` bytes and copies `data` into it.
///
/// Safety
///
/// `data` must be non-null and point to at least `size` readable bytes.
/// The caller must check for a null return to handle allocation failure.
#[no_mangle]
pub unsafe extern "C" fn OPENSSL_memdup(data: *const c_void, size: usize) -> *mut c_void {
    if size == 0 {
        return ptr::null_mut();
    }
    // SAFETY: gbl_malloc is compatible with libc malloc; caller checks for null.
    let ret = unsafe { gbl_malloc(size, 8) };
    if ret.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: ret is non-null and points to `size` writable bytes from gbl_malloc.
    // data is non-null and points to at least `size` readable bytes (OPENSSL_memdup contract).
    unsafe { memcpy(ret, data, size) };
    ret
}

/// void OPENSSL_cleanse(void *ptr, size_t len);
///
/// Safety
///
/// `dest` must be non-null and point to a writable memory region of at least `n` bytes.
#[no_mangle]
pub unsafe extern "C" fn OPENSSL_cleanse(dest: *mut c_void, n: usize) {
    // SAFETY: GBL libc implementation calls are compatible with libc counterparts
    unsafe { memset(dest, 0, n) };
}

/// void ERR_put_error(int library, int unused, int reason, const char *file, unsigned line)
///
/// Used internally by boringssl to report errors that occur. Since only reporting is used by
/// ed25519/sha implementations, we can keep this as a noop.
///
/// If we later need (i.e to pull ECSDA) related methods like:
/// 1. ERR_peek_error
/// 2. ERR_peek_last_error
/// 3. ERR_clear_error
///    ... and so on,
/// then we’ll have to compile crypto/err/err.cc or provide compatible implementations.
///
/// Safety
///
/// Noop implementation - any usage is safe.
#[no_mangle]
pub unsafe extern "C" fn ERR_put_error(
    _library: c_int,
    _unused: c_int,
    _reason: c_int,
    _file: *const c_char,
    _line: c_uint,
) {
    // no-op
}
