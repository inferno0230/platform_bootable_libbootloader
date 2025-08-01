//! Wrappers around libavb sha interactions

#![cfg_attr(not(test), no_std)]

use core::ptr::from_mut;

#[allow(unused_imports)]
use boringssl_bindgen::{
    SHA256_Final, SHA256_Init, SHA256_Update, SHA512_Final, SHA512_Init, SHA512_Update, SHA256_CTX,
    SHA512_CTX,
};

use avb_bindgen::{AvbSHA256Ctx, AvbSHA512Ctx};

/// Stuff
#[no_mangle]
pub unsafe extern "C" fn avb_sha256_init(ctx: *mut AvbSHA256Ctx) {
    unsafe {
        SHA256_Init(from_mut(&mut (*ctx).impl_) as *mut _);
    }
}

/// Stuff
#[no_mangle]
pub unsafe extern "C" fn avb_sha256_update(ctx: *mut AvbSHA256Ctx, data: *const u8, len: usize) {
    unsafe {
        SHA256_Update(from_mut(&mut (*ctx).impl_) as *mut _, data as *const _, len);
    }
}

/// Stuff
#[no_mangle]
pub unsafe extern "C" fn avb_sha256_final(ctx: *mut AvbSHA256Ctx) -> *const u8 {
    unsafe {
        SHA256_Final((*ctx).buf.as_mut_ptr(), from_mut(&mut (*ctx).impl_) as *mut _);
    }
    unsafe { (*ctx).buf.as_ptr() }
}

/// Stuff
#[no_mangle]
pub unsafe extern "C" fn avb_sha512_init(ctx: *mut AvbSHA512Ctx) {
    unsafe {
        SHA512_Init(from_mut(&mut (*ctx).impl_) as *mut _);
    }
}

/// Stuff
#[no_mangle]
pub unsafe extern "C" fn avb_sha512_update(ctx: *mut AvbSHA512Ctx, data: *const u8, len: usize) {
    unsafe {
        SHA512_Update(from_mut(&mut (*ctx).impl_) as *mut _, data as *const _, len);
    }
}

/// Stuff
#[no_mangle]
pub unsafe extern "C" fn avb_sha512_final(ctx: *mut AvbSHA512Ctx) -> *const u8 {
    unsafe {
        SHA512_Final((*ctx).buf.as_mut_ptr(), from_mut(&mut (*ctx).impl_) as *mut _);
    }
    unsafe { (*ctx).buf.as_ptr() }
}
