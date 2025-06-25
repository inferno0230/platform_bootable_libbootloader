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

use boringssl_sysdeps::OPENSSL_cleanse;
use crypto_bindgen::{SHA512_Final, SHA512_Init, SHA512_Update, SHA512_CTX, SHA512_DIGEST_LENGTH};

const SHA512_HASH_LEN: usize = SHA512_DIGEST_LENGTH as usize;

/// A safe wrapper around a C SHA512 context.
pub struct Sha512Ctx(SHA512_CTX);

impl Sha512Ctx {
    /// Creates a new SHA-512 hashing context and initializes it.
    pub fn new() -> Self {
        let mut ctx = SHA512_CTX::default();
        // SAFETY: `ctx` is a properly initialized SHA512_CTX. The pointer passed to
        // `SHA512_Init` is valid and mutable. The function is not expected to retain or
        // dereference the pointer after returning.
        unsafe { SHA512_Init(&mut ctx as *mut _) };
        Self(ctx)
    }

    /// Feeds data into the SHA-512 hashing context.
    pub fn update(&mut self, data: &[u8]) {
        // SAFETY: Passing a valid and uniquely borrowed mutable context to the update function,
        // `data.as_ptr()` is valid for `data.len()` bytes.
        unsafe { SHA512_Update(&mut self.0 as *mut _, data.as_ptr() as _, data.len()) };
    }

    /// Calculates SHA512 digest of data fed to the context and returns byte array with the result.
    pub fn finish(&mut self) -> [u8; SHA512_HASH_LEN] {
        let mut out_data = [0u8; SHA512_HASH_LEN];
        // SAFETY: Context is valid for r/w during the lifetime of the wrapping struct, and
        // output data is valid for writes of `SHA512_DIGEST_LENGTH`. The C function is expected to
        // write exactly `SHA512_DIGEST_LENGTH` bytes to the output, and not retain or dereference
        // pointers after returning.
        unsafe { SHA512_Final(out_data.as_mut_ptr(), &mut self.0 as *mut _) };
        out_data
    }
}

impl Drop for Sha512Ctx {
    fn drop(&mut self) {
        unsafe {
            OPENSSL_cleanse(&mut self.0 as *mut SHA512_CTX as _, core::mem::size_of::<SHA512_CTX>())
        };
    }
}
