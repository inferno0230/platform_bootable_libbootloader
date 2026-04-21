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

//! This crate provides bare-metal system dependencies (`sysdeps`) for BoringSSL
//! along with tests that run on the target platform to verify functional operation.
//!
//! A global memory allocator is required.

#![cfg_attr(not(test), no_std)]

use core::ffi::c_void;
extern crate bssl_sys;

unsafe extern "C" {
    // SAFETY: Deallocates the `EC_GROUP` structure. The pointer must be valid or null.
    unsafe fn EC_GROUP_free(group: *mut c_void);

    // SAFETY: Instantiates a new empty `EC_KEY` structure. Caller is responsible for freeing it.
    // And checking for null return value on error
    unsafe fn EC_KEY_new() -> *mut c_void;

    // SAFETY: Deallocates the `EC_KEY` structure. The pointer must be valid value from EC_KEY_new
    // or null.
    unsafe fn EC_KEY_free(key: *mut c_void);

    // SAFETY: `key` must be not null valid pointer to key.
    //         `group` must be not null valid point to group.
    unsafe fn EC_KEY_set_group(key: *mut c_void, group: *const c_void) -> i32;

    // SAFETY: `key` must be not null valid pointer to key.
    unsafe fn EC_KEY_generate_key(key: *mut c_void) -> i32;

    // SAFETY: `dgst`, `sig`, `siglen`, `key` must be not null pointers to valid structures.
    unsafe fn ECDSA_sign(
        type_: i32,
        dgst: *const u8,
        dgst_len: usize,
        sig: *mut u8,
        siglen: *mut u32,
        key: *mut c_void,
    ) -> i32;

    // SAFETY: `dgst`, `sig`, `key` must be not null pointers to valid structures.
    unsafe fn ECDSA_verify(
        type_: i32,
        dgst: *const u8,
        dgst_len: usize,
        sig: *const u8,
        siglen: usize,
        key: *mut c_void,
    ) -> i32;

    // SAFETY: `dgst`, `sig`, `siglen`, `key` must be not null pointers to valid structures.
    unsafe fn ECDSA_sign_p1363(
        dgst: *const u8,
        dgst_len: usize,
        sig: *mut u8,
        siglen: *mut usize,
        max_siglen: usize,
        key: *mut c_void,
    ) -> i32;

    // SAFETY: `dgst`, `sig`, `key` must be not null pointers to valid structures.
    unsafe fn ECDSA_verify_p1363(
        dgst: *const u8,
        dgst_len: usize,
        sig: *const u8,
        siglen: usize,
        key: *mut c_void,
    ) -> i32;
}

/// A simple test that verifies BoringSSL ECDSA P-256 P-1363 functionality.
///
/// This is intended to be run during boot in debug builds to ensure the baremetal
/// BoringSSL target is working correctly.
pub fn test_boringssl_ecdsa() {
    // SAFETY: Calling static initializer from BoringSSL. Returns non-null on success.
    // Next line verifies it's not null.
    let group = unsafe { bssl_sys::EC_group_p256() as *mut c_void };
    assert!(!group.is_null());

    // SAFETY: Instantiates internal key context. Handled safely.
    // Next line verifies result is not null.
    let key = unsafe { EC_KEY_new() };
    assert!(!key.is_null());

    // SAFETY: key and group are valid pointers created earlier.
    assert_eq!(unsafe { EC_KEY_set_group(key, group) }, 1);

    // SAFETY: key is valid key pointer created earlier.
    assert_eq!(unsafe { EC_KEY_generate_key(key) }, 1);

    let digest = [0u8; 32];
    let mut sig = [0u8; 128];
    let mut siglen = 0u32;

    assert_eq!(
        // SAFETY: digest, sig, siglen, key are valid pointers to structures created earlier.
        unsafe { ECDSA_sign(0, digest.as_ptr(), digest.len(), sig.as_mut_ptr(), &mut siglen, key) },
        1
    );

    assert_eq!(
        // SAFETY: digest, sig, key are valid pointers to structures created earlier.
        unsafe {
            ECDSA_verify(0, digest.as_ptr(), digest.len(), sig.as_ptr(), siglen as usize, key)
        },
        1
    );

    let mut sig_p1363 = [0u8; 128];
    let mut siglen_p1363 = 0usize;

    assert_eq!(
        // SAFETY: digest, sig_p1363, siglen_p1363, key are valid pointers to structures created earlier.
        unsafe {
            ECDSA_sign_p1363(
                digest.as_ptr(),
                digest.len(),
                sig_p1363.as_mut_ptr(),
                &mut siglen_p1363,
                sig_p1363.len(),
                key,
            )
        },
        1
    );

    assert_eq!(
        unsafe {
            // SAFETY: digest, sig_p1363, key are valid pointers to structures created earlier.
            ECDSA_verify_p1363(digest.as_ptr(), digest.len(), sig_p1363.as_ptr(), siglen_p1363, key)
        },
        1
    );

    // SAFETY: key, group are valid not null pointers created earlier.
    unsafe {
        EC_KEY_free(key);
        EC_GROUP_free(group);
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_ecdsa() {
        test_boringssl_ecdsa();
    }
}
