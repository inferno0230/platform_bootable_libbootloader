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

//! This file implements rust wrapper for SHA functions

#![cfg_attr(not(test), no_std)]

use crypto_bindgen::{SHA512, SHA512_DIGEST_LENGTH};

extern crate boringssl_sysdeps;

/// Calculate SHA512
pub fn sha512sum(data: &[u8], out: &mut [u8]) {
    if out.len() != SHA512_DIGEST_LENGTH.try_into().unwrap() {
        panic!("invalid length");
    }
    let data_ptr: *const u8 = data.as_ptr();
    let out_ptr: *mut u8 = out.as_mut_ptr();
    unsafe { SHA512(data_ptr, data.len(), out_ptr) };
}
