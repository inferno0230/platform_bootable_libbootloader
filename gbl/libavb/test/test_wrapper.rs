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

//! Just the boringssl implementation in order to break the dependency on libefi.

extern crate avb_bindgen;
extern crate boringssl_bindgen;

use avb_bindgen::{AvbSHA256Ctx, AvbSHA512Ctx, AVB_SHA_CTX_TAG};
use boringssl_bindgen::{
    SHA256_Final, SHA256_Init, SHA256_Update, SHA512_Final, SHA512_Init, SHA512_Update,
};

use std::ptr::from_mut;

/// BoringSSL only sha256 init.
///
/// Safety:
/// `ctx` must not be NULL.
#[no_mangle]
pub unsafe extern "C" fn avb_sha256_init(ctx: *mut AvbSHA256Ctx) {
    // Safety:
    // Precondition is that `ctx` is not NULL.
    let ctx_ref = unsafe { &mut *ctx };
    ctx_ref.impl_.tag = AVB_SHA_CTX_TAG::AVB_HASH_SSL;
    // Safety:
    // FFI call
    unsafe {
        SHA256_Init(from_mut(&mut ctx_ref.impl_.state.ssl_ctx) as *mut _);
    }
}

/// BoringSSL only sha256 update.
///
/// Safety:
/// `ctx` must not be NULL.
/// `data` must be valid to read for `len` bytes.
#[no_mangle]
pub unsafe extern "C" fn avb_sha256_update(ctx: *mut AvbSHA256Ctx, data: *const u8, len: usize) {
    // Safety:
    // Precondition is that `ctx` is not NULL.
    let ctx_ref = unsafe { &mut *ctx };
    if ctx_ref.impl_.tag != AVB_SHA_CTX_TAG::AVB_HASH_SSL {
        return;
    }
    // Safety:
    // Precondition that `data` is valid to read.
    // FFI call
    unsafe {
        SHA256_Update(from_mut(&mut ctx_ref.impl_.state.ssl_ctx) as *mut _, data as *const _, len);
    }
}

/// BoringSSL only sha256 final.
///
/// Safety:
/// `ctx` must not be NULL.
#[no_mangle]
pub unsafe extern "C" fn avb_sha256_final(ctx: *mut AvbSHA256Ctx) -> *const u8 {
    // Safety:
    // Precondition is that `ctx` is not NULL.
    let ctx_ref = unsafe { &mut *ctx };
    if ctx_ref.impl_.tag == AVB_SHA_CTX_TAG::AVB_HASH_SSL {
        // Safety:
        // FFI call.
        unsafe {
            SHA256_Final(
                ctx_ref.buf.as_mut_ptr(),
                from_mut(&mut ctx_ref.impl_.state.ssl_ctx) as *mut _,
            );
        }
    }

    ctx_ref.impl_.tag = AVB_SHA_CTX_TAG::AVB_HASH_UNKNOWN;
    ctx_ref.buf.as_ptr()
}

/// BoringSSL only 512 init.
///
/// Safety:
/// `ctx` must not be NULL.
#[no_mangle]
pub unsafe extern "C" fn avb_sha512_init(ctx: *mut AvbSHA512Ctx) {
    // Safety:
    // Precondition is that `ctx` is not NULL.
    let ctx_ref = unsafe { &mut *ctx };
    ctx_ref.impl_.tag = AVB_SHA_CTX_TAG::AVB_HASH_SSL;
    unsafe {
        SHA512_Init(from_mut(&mut ctx_ref.impl_.state.ssl_ctx) as *mut _);
    }
}

/// BoringSSL only 512 update.
///
/// Safety:
/// `ctx` must not be NULL.
/// `data` must be valid to read for `len` bytes.
#[no_mangle]
pub unsafe extern "C" fn avb_sha512_update(ctx: *mut AvbSHA512Ctx, data: *const u8, len: usize) {
    // Safety:
    // Precondition is that `ctx` is not NULL.
    let ctx_ref = unsafe { &mut *ctx };
    if ctx_ref.impl_.tag != AVB_SHA_CTX_TAG::AVB_HASH_SSL {
        return;
    }
    // Safety:
    //
    // Precondition that `data` is valid to read.
    // FFI call
    unsafe {
        SHA512_Update(from_mut(&mut ctx_ref.impl_.state.ssl_ctx) as *mut _, data as *const _, len);
    }
}

/// BoringSSL only 512 final.
///
/// Safety:
/// `ctx` must not be NULL.
#[no_mangle]
pub unsafe extern "C" fn avb_sha512_final(ctx: *mut AvbSHA512Ctx) -> *const u8 {
    // Safety:
    // Precondition is that `ctx` is not NULL.
    let ctx_ref = unsafe { &mut *ctx };

    if ctx_ref.impl_.tag == AVB_SHA_CTX_TAG::AVB_HASH_SSL {
        // Safety:
        // FFI call
        unsafe {
            SHA512_Final(
                ctx_ref.buf.as_mut_ptr(),
                from_mut(&mut ctx_ref.impl_.state.ssl_ctx) as *mut _,
            );
        }
    }

    ctx_ref.impl_.tag = AVB_SHA_CTX_TAG::AVB_HASH_UNKNOWN;
    ctx_ref.buf.as_ptr()
}
