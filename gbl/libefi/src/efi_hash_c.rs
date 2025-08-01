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

//! C-visible wrappers for EFI based hash functions.

use alloc::boxed::Box;

use crate::{
    hash2::{Hasher, Sha256, Sha512},
    with_global_efi_entry,
};
use avb_bindgen::avb_abort;
use core::{
    ptr::{copy_nonoverlapping, null_mut},
    slice::from_raw_parts,
};

// TODO(b/439659986): store the hasher by value instead of dynamically
// allocating it.

/// Allocates and initializes a Hasher<Sha256> and return its pointer.
/// Ownership of the Hasher<Sha256> is passed to the caller.
#[no_mangle]
pub extern "C" fn efi_sha256_init() -> *mut Hasher<'static, Sha256> {
    with_global_efi_entry(|e| Hasher::<Sha256>::new(e).ok())
        .ok()
        .flatten()
        .map_or(null_mut(), |h| Box::into_raw(Box::new(h)))
}

/// Adds data to the Hasher<Sha256> context.
///
/// Safety:
/// * `hasher` points to a valid Hasher<Sha256> that has been initialized.
/// * `data` is valid to read for `len` bytes.
#[no_mangle]
pub unsafe extern "C" fn efi_sha256_update(
    hasher: *mut Hasher<'static, Sha256>,
    data: *const u8,
    len: usize,
) {
    if hasher == null_mut() {
        // Safety:
        // * FFI call
        unsafe { avb_abort() };
    }

    // Safety:
    // * It is a precondition that `hasher` is a pointer to a valid
    // Hasher<Sha256>.
    // * It is a precondition that `data` is valid to read for `len` bytes.
    let _ = unsafe { (*hasher).update(from_raw_parts(data, len)) };
}

/// Returns the digest from a Hasher<Sha256>.
///
/// Safety:
/// * `hasher_ptr` points to a pointer to a valid Hasher<Sha256> that has been
/// initialized.
/// * `out` is valid to write for 32 bytes.
#[no_mangle]
pub unsafe extern "C" fn efi_sha256_final(
    hasher_ptr: *mut *mut Hasher<'static, Sha256>,
    out: *mut u8,
) {
    if hasher_ptr == null_mut() {
        // Safety:
        // * FFI call
        unsafe { avb_abort() };
    }

    // Safety:
    // * It is a precondition that `hasher_ptr` is a valid pointer.
    // * It is a precondition that `out` is valid to write for 32 bytes.
    // * `digest` and `out` cannot overlap, so the copy is safe.
    unsafe {
        let digest = Box::from_raw(*hasher_ptr).finalize().unwrap();
        *hasher_ptr = null_mut();
        copy_nonoverlapping(digest.as_ptr(), out, digest.len());
    }
}

/// Allocates and initializes a Hasher<Sha512> and return its pointer.
/// Ownership of the Hasher<Sha512> is passed to the caller.
#[no_mangle]
pub extern "C" fn efi_sha512_init() -> *mut Hasher<'static, Sha512> {
    with_global_efi_entry(|e| Hasher::<Sha512>::new(e).ok())
        .ok()
        .flatten()
        .map_or(null_mut(), |h| Box::into_raw(Box::new(h)))
}

/// Adds data to the Hasher<Sha512> context.
///
/// Safety:
/// * `hasher` points to a valid Hasher<Sha512> that has been initialized.
/// * `data` is valid to read for `len` bytes.
#[no_mangle]
pub unsafe extern "C" fn efi_sha512_update(
    hasher: *mut Hasher<'static, Sha512>,
    data: *const u8,
    len: usize,
) {
    if hasher == null_mut() {
        // Safety:
        // * FFI call
        unsafe { avb_abort() };
    }

    // Safety:
    // * It is a precondition that `hasher` is a pointer to a valid
    // Hasher<Sha512>.
    // * It is a precondition that `data` is valid to read for `len` bytes.
    let _ = unsafe { (*hasher).update(from_raw_parts(data, len)) };
}

/// Returns the digest from a Hasher<Sha512>.
///
/// Safety:
/// * `hasher` points to a pointer to a valid Hasher<Sha512> that has been
/// initialized.
/// * `out` is valid to write for 32 bytes.
#[no_mangle]
pub unsafe extern "C" fn efi_sha512_final(
    hasher_ptr: *mut *mut Hasher<'static, Sha512>,
    out: *mut u8,
) {
    if hasher_ptr == null_mut() {
        // Safety:
        // * FFI call
        unsafe { avb_abort() };
    }

    // Safety:
    // * It is a precondition that `hasher_ptr` is a valid pointer.
    // * It is a precondition that `out` is valid to write for 32 bytes.
    // * `digest` and `out` cannot overlap, so the copy is safe.
    unsafe {
        let digest = Box::from_raw(*hasher_ptr).finalize().unwrap();
        *hasher_ptr = null_mut();
        copy_nonoverlapping(digest.as_ptr(), out, digest.len());
    }
}

#[cfg(test)]
mod test {
    use crate::{
        protocol::{
            hash2::test::{hash2_call_traces, hash_final, hash_init, hash_update},
            service_binding::test::{
                create_child, destroy_child, reinitialized_service_binding_call_traces,
                service_binding_call_traces,
            },
        },
        test::*,
        DeviceHandle, EfiEntry,
    };
    use avb_bindgen::{
        avb_sha256_final, avb_sha256_init, avb_sha256_update, avb_sha512_final, avb_sha512_init,
        avb_sha512_update, AvbSHA256Ctx, AvbSHA512Ctx,
    };
    use boringssl_bindgen::{SHA256, SHA512};
    use efi_types::{EfiHash2Protocol, EfiServiceBindingProtocol, EFI_STATUS_SUCCESS};
    use std::collections::VecDeque;

    /// Pull in the avb bindgen so the linker can find it.
    extern crate avb_bindgen;
    /// Pull in the boringssl bindgen so the linker can find it.
    extern crate boringssl_bindgen;
    extern crate boringssl_sysdeps;

    const DATA: &'static str = "Well if it seems to be real, it' s illusion ";
    #[test]
    fn test_sha256_ssl() {
        run_test(|image_handle, systab_ptr| {
            let efi_entry = EfiEntry { image_handle, systab_ptr };
            hash2_call_traces().with(|traces| {
                *traces.borrow_mut() = Default::default();
            });

            crate::GLOBAL_EFI_ENTRY
                .with(|e| *e.borrow_mut() = Some(std::ptr::from_ref(&efi_entry)));
            let mut ctx: AvbSHA256Ctx = Default::default();
            let ctx_ptr = std::ptr::from_mut(&mut ctx);

            // Safety:
            // * `ctx_ptr` is a valid pointer to a AvbSHA256Ctx.
            // * `DATA.as_ptr()` is valid to read for `DATA.len()` bytes.
            unsafe {
                avb_sha256_init(ctx_ptr);
                avb_sha256_update(ctx_ptr, DATA.as_ptr(), DATA.len());
                avb_sha256_final(ctx_ptr);
            }

            hash2_call_traces().with(|traces| {
                let traces = traces.borrow();
                assert_eq!(traces.init.call_count, 0);
                assert_eq!(traces.update.call_count, 0);
                assert_eq !(traces.r #final.call_count, 0);
            });

            let mut expected = [0u8; 32];
            // Safety:
            // * `DATA.as_ptr()` is valid to read for `DATA.len()` bytes.
            // * `expected` is valid to write for the expected length.
            unsafe {
                SHA256(DATA.as_ptr(), DATA.len(), expected.as_mut_ptr());
            }

            // Note: we aren't interested in the value of the digest
            //       so much as that the right calls are being made.
            //       In the SSL backed implementation, the easiest way to check
            //       this is by actually computing the digest.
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
            hash2_call_traces().with(|traces| {
                *traces.borrow_mut() = Default::default();
            });

            crate::GLOBAL_EFI_ENTRY
                .with(|e| *e.borrow_mut() = Some(std::ptr::from_ref(&efi_entry)));
            let mut ctx: AvbSHA256Ctx = Default::default();
            let ctx_ptr = std::ptr::from_mut(&mut ctx);

            // Safety:
            // * `ctx_ptr` is a valid pointer to a AvbSHA256Ctx.
            // * `DATA.as_ptr()` is valid to read for `DATA.len()` bytes.
            unsafe {
                avb_sha256_init(ctx_ptr);
                avb_sha256_update(ctx_ptr, DATA.as_ptr(), DATA.len());
                avb_sha256_final(ctx_ptr);
            }

            service_binding_call_traces().with(|traces| {
                let traces = traces.borrow();

                assert_eq!(traces.destroy_child_trace.inputs, [(2 as *mut _)]);
            });

            // Note: we aren't interested in the value of the digest
            //       so much as that the right calls are being made.
            //       In the EFI backed implementation, that's checked by call
            //       count.
            hash2_call_traces().with(|traces| {
                let traces = traces.borrow();
                assert_eq!(traces.init.call_count, 1);
                assert_eq!(traces.update.call_count, 1);
                assert_eq !(traces.r #final.call_count, 1);
            });
        });
    }

    #[test]
    fn test_sha512_ssl() {
        run_test(|image_handle, systab_ptr| {
            let efi_entry = EfiEntry { image_handle, systab_ptr };
            hash2_call_traces().with(|traces| {
                *traces.borrow_mut() = Default::default();
            });

            crate::GLOBAL_EFI_ENTRY
                .with(|e| *e.borrow_mut() = Some(std::ptr::from_ref(&efi_entry)));
            // Set up the traces, but don't hook them up to anything.
            // Run init, update, final, check the hash of the final,
            // verify that the traces are 0.
            let mut ctx: AvbSHA512Ctx = Default::default();
            let ctx_ptr = std::ptr::from_mut(&mut ctx);

            // Safety:
            // * `ctx_ptr` is a valid pointer to a AvbSHA512Ctx.
            // * `DATA.as_ptr()` is valid to read for `DATA.len()` bytes.
            unsafe {
                avb_sha512_init(ctx_ptr);
                avb_sha512_update(ctx_ptr, DATA.as_ptr(), DATA.len());
                avb_sha512_final(ctx_ptr);
            }

            hash2_call_traces().with(|traces| {
                let traces = traces.borrow();
                assert_eq!(traces.init.call_count, 0);
                assert_eq!(traces.update.call_count, 0);
                assert_eq !(traces.r #final.call_count, 0);
            });

            let mut expected = [0u8; 64];
            // Safety:
            // * `DATA.as_ptr()` is valid to read for `DATA.len()` bytes.
            // * `expected` is valid to write for the expected length.
            unsafe {
                SHA512(DATA.as_ptr(), DATA.len(), expected.as_mut_ptr());
            }

            // Note: we aren't interested in the value of the digest
            //       so much as that the right calls are being made.
            //       In the SSL backed implementation, the easiest way to check
            //       this is by actually computing the digest.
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

            hash2_call_traces().with(|traces| {
                *traces.borrow_mut() = Default::default();
            });

            crate::GLOBAL_EFI_ENTRY
                .with(|e| *e.borrow_mut() = Some(std::ptr::from_ref(&efi_entry)));
            let mut ctx: AvbSHA512Ctx = Default::default();
            let ctx_ptr = std::ptr::from_mut(&mut ctx);

            // Safety:
            // * `ctx_ptr` is a valid pointer to a AvbSHA512Ctx.
            // * `DATA.as_ptr()` is valid to read for `DATA.len()` bytes.
            unsafe {
                avb_sha512_init(ctx_ptr);
                avb_sha512_update(ctx_ptr, DATA.as_ptr(), DATA.len());
                avb_sha512_final(ctx_ptr);
            }

            service_binding_call_traces().with(|traces| {
                let traces = traces.borrow();

                assert_eq!(traces.destroy_child_trace.inputs, [(2 as *mut _)]);
            });

            // Note: we aren't interested in the value of the digest
            //       so much as that the right calls are being made.
            //       In the EFI backed implementation, that's checked by call
            //       count.
            hash2_call_traces().with(|traces| {
                let traces = traces.borrow();
                assert_eq!(traces.init.call_count, 1);
                assert_eq!(traces.update.call_count, 1);
                assert_eq !(traces.r #final.call_count, 1);
            });
        });
    }
}
