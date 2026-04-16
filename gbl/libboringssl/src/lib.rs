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

use core::ffi::c_void;

extern "Rust" {
    fn gbl_print(d: &dyn core::fmt::Display);
}

macro_rules! gbl_println {
    ($($arg:tt)*) => {
        gbl_print(&format_args!($($arg)*));
        gbl_print(&"\n");
    }
}

/// A simple test that verifies BoringSSL ECDSA P-256 functionality.
///
/// This is intended to be run during boot in debug builds to ensure the baremetal
/// BoringSSL target is working correctly.
pub fn test_boringssl_ecdsa() {
    // SAFETY: gbl_print is expected to be provided by the platform.
    unsafe {
        gbl_println!("test_boringssl_ecdsa start");
    }
    extern "C" {
        fn EC_GROUP_new_by_curve_name(nid: i32) -> *mut c_void;
        fn EC_GROUP_free(group: *mut c_void);
        fn EC_KEY_new() -> *mut c_void;
        fn EC_KEY_free(key: *mut c_void);
        fn EC_KEY_set_group(key: *mut c_void, group: *const c_void) -> i32;
        fn EC_KEY_generate_key(key: *mut c_void) -> i32;
        fn ECDSA_sign(
            type_: i32,
            dgst: *const u8,
            dgst_len: usize,
            sig: *mut u8,
            siglen: *mut u32,
            key: *mut c_void,
        ) -> i32;
        fn ECDSA_verify(
            type_: i32,
            dgst: *const u8,
            dgst_len: usize,
            sig: *const u8,
            siglen: usize,
            key: *mut c_void,
        ) -> i32;
        fn ECDSA_sign_p1363(
            dgst: *const u8,
            dgst_len: usize,
            sig: *mut u8,
            siglen: *mut usize,
            max_siglen: usize,
            key: *mut c_void,
        ) -> i32;
        fn ECDSA_verify_p1363(
            dgst: *const u8,
            dgst_len: usize,
            sig: *const u8,
            siglen: usize,
            key: *mut c_void,
        ) -> i32;
    }

    const NID_X9_62_PRIME256V1: i32 = 415;

    // SAFETY: BoringSSL FFI calls.
    unsafe {
        gbl_println!("Creating EC_GROUP...");
        let group = EC_GROUP_new_by_curve_name(NID_X9_62_PRIME256V1);
        assert!(!group.is_null());

        gbl_println!("Creating EC_KEY...");
        let key = EC_KEY_new();
        assert!(!key.is_null());
        gbl_println!("Setting EC_GROUP to EC_KEY...");
        assert_eq!(EC_KEY_set_group(key, group), 1);
        gbl_println!("Generating EC_KEY...");
        assert_eq!(EC_KEY_generate_key(key), 1);

        let digest = [0u8; 32];
        let mut sig = [0u8; 128];
        let mut siglen = 0u32;

        gbl_println!("Testing ECDSA_sign...");
        assert_eq!(
            ECDSA_sign(0, digest.as_ptr(), digest.len(), sig.as_mut_ptr(), &mut siglen, key),
            1
        );
        gbl_println!("Testing ECDSA_verify...");
        assert_eq!(
            ECDSA_verify(0, digest.as_ptr(), digest.len(), sig.as_ptr(), siglen as usize, key),
            1
        );

        let mut sig_p1363 = [0u8; 128];
        let mut siglen_p1363 = 0usize;
        gbl_println!("Testing ECDSA_sign_p1363...");
        assert_eq!(
            ECDSA_sign_p1363(
                digest.as_ptr(),
                digest.len(),
                sig_p1363.as_mut_ptr(),
                &mut siglen_p1363,
                sig_p1363.len(),
                key
            ),
            1
        );
        gbl_println!("Testing ECDSA_verify_p1363...");
        assert_eq!(
            ECDSA_verify_p1363(
                digest.as_ptr(),
                digest.len(),
                sig_p1363.as_ptr(),
                siglen_p1363,
                key
            ),
            1
        );

        gbl_println!("Freeing keys...");
        EC_KEY_free(key);
        EC_GROUP_free(group);
    }
    // SAFETY: gbl_print is expected to be provided by the platform.
    unsafe {
        gbl_println!("test_boringssl_ecdsa end");
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_ecdsa_p256() {
        #[no_mangle]
        extern "Rust" fn gbl_print_string(_s: &dyn core::fmt::Display) {}

        #[no_mangle]
        extern "Rust" fn gbl_print(_s: &dyn core::fmt::Display) {}

        test_boringssl_ecdsa();
    }
}
