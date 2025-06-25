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

//! This file implements Rust wrappers boringssl crypto functions

#![cfg_attr(not(test), no_std)]

use crypto_bindgen::{SHA512, SHA512_DIGEST_LENGTH};

const SHA512_HASH_LEN: usize = SHA512_DIGEST_LENGTH as usize;

/// Calculate SHA512 digest of input data and write it to the output slice.
pub fn sha512sum(in_data: &[u8]) -> [u8; SHA512_HASH_LEN] {
    let mut out_data = [0u8; SHA512_HASH_LEN];
    // SAFETY: Input data is valid for reads of slice length, and output data is valid for writes of
    // `SHA512_DIGEST_LENGTH`. The C function is expected to write exactly `SHA512_DIGEST_LENGTH`
    // bytes to the output, not read beyond input length, and not retain or dereference pointers
    // after returning.
    unsafe { SHA512(in_data.as_ptr(), in_data.len(), out_data.as_mut_ptr()) };
    out_data
}
