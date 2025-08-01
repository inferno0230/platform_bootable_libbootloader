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

//! Wrappers for libavb SHA interactions

/// Pull in the boringssl bindgen so the linker can find it.
extern crate boringssl_bindgen;

use alloc::boxed::Box;
use avb_bindgen::{AvbSHA256Ctx, AvbSHA512Ctx, AVB_SHA_CTX_TAG};
use boringssl_bindgen::{
    SHA256_Final, SHA256_Init, SHA256_Update, SHA512_Final, SHA512_Init, SHA512_Update,
};
use core::{
    ptr::{from_mut, null_mut},
    slice,
};

use crate::{
    hash2::{Hasher, Sha256, Sha512},
    with_global_efi_entry,
};

/// Initialize AvbSHA256 context.
///
/// Safety:
/// * `ctx` must not be NULL.
/// * Caller must not modify `ctx` directly after return or access its fields.
#[no_mangle]
pub unsafe extern "C" fn avb_sha256_init(ctx: *mut AvbSHA256Ctx) {
    // Safety:
    // * It is a precondition that `ctx` be a pointer to a valid `AvbSHA256Ctx`.
    let ctx_ref = unsafe { &mut *ctx };

    let hasher =
        with_global_efi_entry(|e| Hasher::<Sha256>::new(e).map(Box::new).ok()).ok().flatten();

    let tag = if let Some(hasher) = hasher {
        ctx_ref.impl_.state.efi_hasher = Box::into_raw(hasher) as *mut _;
        AVB_SHA_CTX_TAG::AVB_HASH_EFI
    } else {
        // Safety:
        // `ctx` is not NULL.
        unsafe {
            SHA256_Init(from_mut(&mut ctx_ref.impl_.state.ssl_ctx) as *mut _);
        }
        AVB_SHA_CTX_TAG::AVB_HASH_SSL
    };

    ctx_ref.impl_.tag = tag;
}

/// Update AvbSHA256 context with additional data.
///
/// Safety:
/// * `ctx` must not be NULL.
/// * `ctx` must have been initialized by a call to `avb_sha256_init`.
/// * Caller must not have manipulated `ctx` directly after calling `avb_sha256_init`
///   except for calls to `avb_sha256_update`.
/// * `data` must be valid for `len` byte sized reads.
#[no_mangle]
pub unsafe extern "C" fn avb_sha256_update(ctx: *mut AvbSHA256Ctx, data: *const u8, len: usize) {
    // Safety:
    // * It is a precondition that `ctx` is not NULL and has not been
    //   directly read or written to by the caller except through
    //   `avb_sha_256_init` and `avb_sha_256_update`.
    let ctx_ref = unsafe { &mut *ctx };
    if ctx_ref.impl_.tag == AVB_SHA_CTX_TAG::AVB_HASH_EFI {
        // Safety:
        // * It is a precondition that the caller has not manipulated `ctx` directly,
        //   so `ctx.impl_.state.efi_hasher` is the valid field set by `avb_sha256_init`.
        let hasher = unsafe { ctx_ref.impl_.state.efi_hasher } as *mut Hasher<Sha256>;
        // Safety:
        // * `hasher` points to a valid `Hasher<Sha256>`.
        // * It is a precondition that [`data`; `len`) be a valid slice.
        let _ = unsafe { (*hasher).update(slice::from_raw_parts(data, len)) };
    } else if ctx_ref.impl_.tag == AVB_SHA_CTX_TAG::AVB_HASH_SSL {
        // Safety:
        // * It is a precondition that the caller has not manipulated `ctx` directly,
        //  so `ctx.impl_.state.ssl_ctx` is the valid field set by `avb_sha256_init`.
        // * It is a precondition that [`data`; `len`) be a valid slice.
        unsafe {
            SHA256_Update(
                from_mut(&mut ctx_ref.impl_.state.ssl_ctx) as *mut _,
                data as *const _,
                len,
            );
        }
    }
}

/// Return the SHA256 hash of the input data.
///
/// Safety:
/// * `ctx` must not be NULL.
/// * `ctx` must have been initialized by a call to `avb_sha256_init`.
/// * Caller must not have manipulated `ctx` directly after calling `avb_sha256_init`
///   except for calls to `avb_sha256_update`.
/// * The caller must guarantee that the returned pointer does not outlive `ctx`.
#[no_mangle]
pub unsafe extern "C" fn avb_sha256_final(ctx: *mut AvbSHA256Ctx) -> *const u8 {
    // Safety:
    // * It is a precondition that `ctx` is not NULL and has not been
    //   directly read or written to by the caller except through
    //   `avb_sha_256_init` and `avb_sha_256_update`.
    let ctx_ref = unsafe { &mut *ctx };

    if ctx_ref.impl_.tag == AVB_SHA_CTX_TAG::AVB_HASH_EFI {
        // In case the caller calls avb_sha256_final multiple times on
        // the same ctx, this prevents a double free and prevents
        // creating a Box from a NULL pointer.
        ctx_ref.impl_.tag = AVB_SHA_CTX_TAG::AVB_HASH_SSL;
        // Safety:
        // * If caller has not manipulated `ctx`, `hasher` now points
        //   to a valid `Hasher<Sha256>`.
        // * It is a precondition that the caller not read the fields of `ctx`,
        //   so `hasher` owns its value.
        let hasher =
            unsafe { Box::from_raw(ctx_ref.impl_.state.efi_hasher as *mut Hasher<Sha256>) };
        ctx_ref.buf = hasher.finalize().unwrap();
        ctx_ref.impl_.state.efi_hasher = null_mut() as *mut _;
    } else if ctx_ref.impl_.tag == AVB_SHA_CTX_TAG::AVB_HASH_SSL {
        // Safety:
        // * It is a precondition that the caller has not manipulated `ctx` directly,
        //  so `ctx.impl_.state.ssl_ctx` is the valid field set by `avb_sha256_init`.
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

/// Initialize AvbSHA512 context.
///
/// Safety:
/// * `ctx` must not be NULL.
/// * Caller must not modify `ctx` directly after return or access its fields.
#[no_mangle]
pub unsafe extern "C" fn avb_sha512_init(ctx: *mut AvbSHA512Ctx) {
    // Safety:
    // * It is a precondition that `ctx` be a pointer to a valid `AvbSHA512Ctx`.
    let ctx_ref = unsafe { &mut *ctx };

    let hasher =
        with_global_efi_entry(|e| Hasher::<Sha512>::new(e).map(Box::new).ok()).ok().flatten();

    let tag = if let Some(hasher) = hasher {
        ctx_ref.impl_.state.efi_hasher = Box::into_raw(hasher) as *mut _;
        AVB_SHA_CTX_TAG::AVB_HASH_EFI
    } else {
        // Safety:
        // `ctx` is not NULL.
        unsafe {
            SHA512_Init(from_mut(&mut ctx_ref.impl_.state.ssl_ctx) as *mut _);
        }
        AVB_SHA_CTX_TAG::AVB_HASH_SSL
    };

    ctx_ref.impl_.tag = tag;
}

/// Update AvbSHA512 context with additional data.
///
/// Safety:
/// * `ctx` must not be NULL.
/// * `ctx` must have been initialized by a call to `avb_sha512_init`.
/// * Caller must not have manipulated `ctx` directly after calling `avb_sha512_init`
///   except for calls to `avb_sha512_update`.
/// * `data` must be valid for `len` byte sized reads.
#[no_mangle]
pub unsafe extern "C" fn avb_sha512_update(ctx: *mut AvbSHA512Ctx, data: *const u8, len: usize) {
    // Safety:
    // * It is a precondition that `ctx` is not NULL and has not been
    //   directly read or written to by the caller except through
    //   `avb_sha_512_init` and `avb_sha_512_update`.
    let ctx_ref = unsafe { &mut *ctx };
    if ctx_ref.impl_.tag == AVB_SHA_CTX_TAG::AVB_HASH_EFI {
        // Safety:
        // * It is a precondition that the caller has not manipulated `ctx` directly,
        //   so `ctx.impl_.state.efi_hasher` is the valid field set by `avb_sha512_init`.
        let hasher = unsafe { ctx_ref.impl_.state.efi_hasher } as *mut Hasher<Sha512>;
        // Safety:
        // * `hasher` points to a valid `Hasher<Sha512>`.
        // * It is a precondition that [`data`; `len`) be a valid slice.
        let _ = unsafe { (*hasher).update(slice::from_raw_parts(data, len)) };
    } else if ctx_ref.impl_.tag == AVB_SHA_CTX_TAG::AVB_HASH_SSL {
        // Safety:
        // * It is a precondition that the caller has not manipulated `ctx` directly,
        //  so `ctx.impl_.state.ssl_ctx` is the valid field set by `avb_sha512_init`.
        // * It is a precondition that [`data`; `len`) be a valid slice.
        unsafe {
            SHA512_Update(
                from_mut(&mut ctx_ref.impl_.state.ssl_ctx) as *mut _,
                data as *const _,
                len,
            );
        }
    }
}

/// Return the SHA512 hash of the input data.
///
/// Safety:
/// * `ctx` must not be NULL.
/// * `ctx` must have been initialized by a call to `avb_sha512_init`.
/// * Caller must not have manipulated `ctx` directly after calling `avb_sha512_init`
///   except for calls to `avb_sha512_update`.
/// * The caller must guarantee that the returned pointer does not outlive `ctx`.
#[no_mangle]
pub unsafe extern "C" fn avb_sha512_final(ctx: *mut AvbSHA512Ctx) -> *const u8 {
    // Safety:
    // * It is a precondition that `ctx` is not NULL and has not been
    //   directly read or written to by the caller except through
    //   `avb_sha_512_init` and `avb_sha_512_update`.
    let ctx_ref = unsafe { &mut *ctx };

    if ctx_ref.impl_.tag == AVB_SHA_CTX_TAG::AVB_HASH_EFI {
        // In case the caller calls avb_sha512_final multiple times on
        // the same ctx, this prevents a double free and prevents
        // creating a Box from a NULL pointer.
        ctx_ref.impl_.tag = AVB_SHA_CTX_TAG::AVB_HASH_SSL;
        // Safety:
        // * If caller has not manipulated `ctx`, `hasher` now points
        //   to a valid `Hasher<Sha512>`.
        // * It is a precondition that the caller not read the fields of `ctx`,
        //   so `hasher` owns its value.
        let hasher =
            unsafe { Box::from_raw(ctx_ref.impl_.state.efi_hasher as *mut Hasher<Sha512>) };
        ctx_ref.buf = hasher.finalize().unwrap();
        ctx_ref.impl_.state.efi_hasher = null_mut() as *mut _;
    } else if ctx_ref.impl_.tag == AVB_SHA_CTX_TAG::AVB_HASH_SSL {
        // Safety:
        // * It is a precondition that the caller has not manipulated `ctx` directly,
        //  so `ctx.impl_.state.ssl_ctx` is the valid field set by `avb_sha512_init`.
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

#[cfg(test)]
mod test {
    use super::*;
    use crate::test::*;
    use crate::{
        protocol::{
            hash2::test::{hash2_call_traces, hash_final, hash_init, hash_update},
            service_binding::test::{
                create_child, destroy_child, reinitialized_service_binding_call_traces,
                service_binding_call_traces,
            },
        },
        DeviceHandle, EfiEntry,
    };
    use avb_bindgen::{AvbSHA256Ctx, AvbSHA512Ctx};
    use boringssl_bindgen::{SHA256, SHA512};
    use efi_types::{EfiHash2Protocol, EfiServiceBindingProtocol, EFI_STATUS_SUCCESS};
    use std::collections::VecDeque;

    /// Pull in the avb bindgen so the linker can find it.
    extern crate avb_bindgen;
    /// Pull in the boringssl bindgen so the linker can find it.
    extern crate boringssl_bindgen;

    extern crate boringssl_sysdeps;

    const DATA: &'static str = "Well if it seems to be real, it's illusion";

    #[test]
    fn test_sh256_ssl() {
        run_test(|image_handle, systab_ptr| {
            let efi_entry = EfiEntry { image_handle, systab_ptr };

            crate::GLOBAL_EFI_ENTRY
                .with(|e| *e.borrow_mut() = Some(std::ptr::from_ref(&efi_entry)));
            // Set up the traces, but don't hook them up to anything.
            // Run init, update, final, check the hash of the final,
            // verify that the traces are 0.
            let mut ctx: AvbSHA256Ctx = Default::default();
            let ctx_ptr = std::ptr::from_mut(&mut ctx);
            unsafe { avb_sha256_init(ctx_ptr) };
            unsafe { avb_sha256_update(ctx_ptr, DATA.as_ptr(), DATA.len()) };
            unsafe { avb_sha256_final(ctx_ptr) };

            hash2_call_traces().with(|traces| {
                let traces = traces.borrow();
                assert_eq!(traces.init.call_count, 0);
                assert_eq!(traces.update.call_count, 0);
                assert_eq!(traces.r#final.call_count, 0);
            });

            let mut expected = [0u8; 32];
            unsafe {
                SHA256(DATA.as_ptr(), DATA.len(), expected.as_mut_ptr());
            }

            // Note: we aren't interested in the value of the digest
            //       so much as that the right calls are being made.
            //       In the SSL backed implementation, the only way to check this
            //       is by actually computing the digest.
            assert_eq!(expected, ctx.buf);
        });
    }

    #[test]
    fn test_sha256_efi() {
        run_test(|image_handle, systab_ptr| {
            let efi_entry = EfiEntry { image_handle, systab_ptr };
            let mut handles = [DeviceHandle(1 as *mut _)];

            let mut h2_sp = EfiServiceBindingProtocol {
                create_child: Some(create_child),
                destroy_child: Some(destroy_child),
            };

            let mut h2_p = EfiHash2Protocol {
                hash_init: Some(hash_init),
                hash_update: Some(hash_update),
                hash_final: Some(hash_final),
                ..Default::default()
            };

            efi_call_traces().with(|traces| {
                let mut traces = traces.borrow_mut();

                traces.locate_handle_buffer_trace.outputs =
                    VecDeque::from([(handles.len(), handles.as_mut_ptr())]);

                traces.open_protocol_trace.outputs =
                    VecDeque::from([(as_efi_handle(&mut h2_sp), EFI_STATUS_SUCCESS)]);

                let interface = &mut h2_p as *mut _;
                traces.handle_protocol_trace.outputs.push_back(interface as *mut _);
            });

            reinitialized_service_binding_call_traces().with(|traces| {
                let mut traces = traces.borrow_mut();

                traces.create_child_trace.outputs =
                    VecDeque::from([(2 as *mut _, EFI_STATUS_SUCCESS)]);
            });

            crate::GLOBAL_EFI_ENTRY
                .with(|e| *e.borrow_mut() = Some(std::ptr::from_ref(&efi_entry)));
            // Set up the traces, but don't hook them up to anything.
            // Run init, update, final, check the hash of the final,
            // verify that the traces are 0.
            let mut ctx: AvbSHA256Ctx = Default::default();
            let ctx_ptr = std::ptr::from_mut(&mut ctx);
            unsafe { avb_sha256_init(ctx_ptr) };
            unsafe { avb_sha256_update(ctx_ptr, DATA.as_ptr(), DATA.len()) };
            let _ = unsafe { avb_sha256_final(ctx_ptr) };

            service_binding_call_traces().with(|traces| {
                let traces = traces.borrow();

                assert_eq!(traces.destroy_child_trace.inputs, [(2 as *mut _)]);
            });

            // Note: we aren't interested in the value of the digest
            //       so much as that the right calls are being made.
            //       In the EFI backed implementation, that's checked by call count.
            hash2_call_traces().with(|traces| {
                let traces = traces.borrow();
                assert_eq!(traces.init.call_count, 1);
                assert_eq!(traces.update.call_count, 1);
                assert_eq!(traces.r#final.call_count, 1);
            });
        });
    }

    #[test]
    fn test_sh512_ssl() {
        run_test(|image_handle, systab_ptr| {
            let efi_entry = EfiEntry { image_handle, systab_ptr };

            crate::GLOBAL_EFI_ENTRY
                .with(|e| *e.borrow_mut() = Some(std::ptr::from_ref(&efi_entry)));
            // Set up the traces, but don't hook them up to anything.
            // Run init, update, final, check the hash of the final,
            // verify that the traces are 0.
            let mut ctx: AvbSHA512Ctx = Default::default();
            let ctx_ptr = std::ptr::from_mut(&mut ctx);
            unsafe { avb_sha512_init(ctx_ptr) };
            unsafe { avb_sha512_update(ctx_ptr, DATA.as_ptr(), DATA.len()) };
            unsafe { avb_sha512_final(ctx_ptr) };

            hash2_call_traces().with(|traces| {
                let traces = traces.borrow();
                assert_eq!(traces.init.call_count, 0);
                assert_eq!(traces.update.call_count, 0);
                assert_eq!(traces.r#final.call_count, 0);
            });

            let mut expected = [0u8; 64];
            unsafe {
                SHA512(DATA.as_ptr(), DATA.len(), expected.as_mut_ptr());
            }

            // Note: we aren't interested in the value of the digest
            //       so much as that the right calls are being made.
            //       In the SSL backed implementation, the only way to check this
            //       is by actually computing the digest.
            assert_eq!(expected, ctx.buf);
        });
    }

    #[test]
    fn test_sha512_efi() {
        run_test(|image_handle, systab_ptr| {
            let efi_entry = EfiEntry { image_handle, systab_ptr };
            let mut handles = [DeviceHandle(1 as *mut _)];

            let mut h2_sp = EfiServiceBindingProtocol {
                create_child: Some(create_child),
                destroy_child: Some(destroy_child),
            };

            let mut h2_p = EfiHash2Protocol {
                hash_init: Some(hash_init),
                hash_update: Some(hash_update),
                hash_final: Some(hash_final),
                ..Default::default()
            };

            efi_call_traces().with(|traces| {
                let mut traces = traces.borrow_mut();

                traces.locate_handle_buffer_trace.outputs =
                    VecDeque::from([(handles.len(), handles.as_mut_ptr())]);

                traces.open_protocol_trace.outputs =
                    VecDeque::from([(as_efi_handle(&mut h2_sp), EFI_STATUS_SUCCESS)]);

                let interface = &mut h2_p as *mut _;
                traces.handle_protocol_trace.outputs.push_back(interface as *mut _);
            });

            reinitialized_service_binding_call_traces().with(|traces| {
                let mut traces = traces.borrow_mut();

                traces.create_child_trace.outputs =
                    VecDeque::from([(2 as *mut _, EFI_STATUS_SUCCESS)]);
            });

            crate::GLOBAL_EFI_ENTRY
                .with(|e| *e.borrow_mut() = Some(std::ptr::from_ref(&efi_entry)));
            // Set up the traces, but don't hook them up to anything.
            // Run init, update, final, check the hash of the final,
            // verify that the traces are 0.
            let mut ctx: AvbSHA512Ctx = Default::default();
            let ctx_ptr = std::ptr::from_mut(&mut ctx);
            unsafe { avb_sha512_init(ctx_ptr) };
            unsafe { avb_sha512_update(ctx_ptr, DATA.as_ptr(), DATA.len()) };
            let _ = unsafe { avb_sha512_final(ctx_ptr) };

            service_binding_call_traces().with(|traces| {
                let traces = traces.borrow();

                assert_eq!(traces.destroy_child_trace.inputs, [(2 as *mut _)]);
            });

            // Note: we aren't interested in the value of the digest
            //       so much as that the right calls are being made.
            //       In the EFI backed implementation, that's checked by call count.
            hash2_call_traces().with(|traces| {
                let traces = traces.borrow();
                assert_eq!(traces.init.call_count, 1);
                assert_eq!(traces.update.call_count, 1);
                assert_eq!(traces.r#final.call_count, 1);
            });
        });
    }
}
