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

//! Rust wrapper for `EFI_HASH2_PROTOCOL`.

use crate::{
    efi_call,
    protocol::{
        service_binding::{ProtocolBinder, ServiceBindingProtocolInfo},
        Protocol, ProtocolInfo,
    },
    EfiEntry,
};
use core::marker::PhantomData;
use efi_types::{
    EfiGuid, EfiHash2Output, EfiHash2Protocol, EfiMd5Hash2, EfiSha1Hash2, EfiSha224Hash2,
    EfiSha256Hash2, EfiSha384Hash2, EfiSha512Hash2,
};
use liberror::Result;

mod private {
    pub trait Sealed {}
}

/// Definition for a hash algorithm used by the EfiHash2Protocol.
///
/// # Safety
///
/// * It is the implementor's responsibility to guarantee that Self::Output
///   is the correct output type for the hash algorthm.
/// * It is the implementor's responsibility to guarantee that Self::digest
///   returns the correct field from EfiHash2Output.
///
/// Note: the HashAlgorithm trait is sealed. Callers cannot implement it themselves.
pub unsafe trait HashAlgorithm: private::Sealed {
    /// The GUID used to reference the algorithm.
    const GUID: EfiGuid;

    /// The type of the digest.
    type DigestType;

    /// Access the relevant hash digest field in a `EfiHash2Output` union.
    ///
    /// # Safety
    ///
    /// * It is the caller's responsibility to guarantee that `output` has been
    ///   initialized with the appropriate union member.
    unsafe fn digest(output: EfiHash2Output) -> Self::DigestType;
}

macro_rules! hash_algo {
    ($algo_name:ident, $field_name:ident, $digest_type:ident, $GUID:expr) => {
        /// Wrapper for `$digest_type`.
        #[derive(Debug)]
        pub struct $algo_name;

        impl private::Sealed for $algo_name {}

        /// SAFETY:
        /// * `$field_name` is the correct field to access
        ///   for a message of type $algo_name.
        unsafe impl HashAlgorithm for $algo_name {
            const GUID: EfiGuid = $GUID;

            type DigestType = $digest_type;

            /// SAFETY:
            /// * Caller is required to verify that `HashAlgorithm::DigestType`
            ///   is the active field of `output`.
            unsafe fn digest(output: EfiHash2Output) -> Self::DigestType {
                unsafe { output.$field_name }
            }
        }
    };
}

hash_algo!(
    Md5,
    md5_hash,
    EfiMd5Hash2,
    EfiGuid::new(0xaf7c79c, 0x65b5, 0x4319, [0xb0, 0xae, 0x44, 0xec, 0x48, 0x4e, 0x4a, 0xd7])
);

hash_algo!(
    Sha1,
    sha1_hash,
    EfiSha1Hash2,
    EfiGuid::new(0x2ae9d80f, 0x3fb2, 0x4095, [0xb7, 0xb1, 0xe9, 0x31, 0x57, 0xb9, 0x46, 0xb6])
);

hash_algo!(
    Sha224,
    sha224_hash,
    EfiSha224Hash2,
    EfiGuid::new(0x8df01a06, 0x9bd5, 0x4bf7, [0xb0, 0x21, 0xdb, 0x4f, 0xd9, 0xcc, 0xf4, 0x5b])
);

hash_algo!(
    Sha256,
    sha256_hash,
    EfiSha256Hash2,
    EfiGuid::new(0x51aa59de, 0xfdf2, 0x4ea3, [0xbc, 0x63, 0x87, 0x5f, 0xb7, 0x84, 0x2e, 0xe9])
);

hash_algo!(
    Sha384,
    sha384_hash,
    EfiSha384Hash2,
    EfiGuid::new(0xefa96432, 0xde33, 0x4dd2, [0xae, 0xe6, 0x32, 0x8c, 0x33, 0xdf, 0x77, 0x7a])
);

hash_algo!(
    Sha512,
    sha512_hash,
    EfiSha512Hash2,
    EfiGuid::new(0xcaa4381e, 0x750c, 0x4770, [0xb8, 0x70, 0x7a, 0x23, 0xb4, 0xe4, 0x21, 0x30])
);

// Note: the Hash2Protocol is not exported because
//       1) It must be created and destroyed via the ServiceBindingProtocol.
//       2) Its API requires manual coordination between initiating the hash
//          and accessing the correct field in the output union.
//
// Callers should use the `hash` and `Hasher` interfaces instead.
struct Hash2Protocol;

impl ProtocolInfo for Hash2Protocol {
    type InterfaceType = EfiHash2Protocol;

    const GUID: EfiGuid =
        EfiGuid::new(0x55b1d734, 0xc5e1, 0x49db, [0x96, 0x47, 0xb1, 0x6a, 0xfb, 0xe, 0x30, 0x5b]);
}

impl Protocol<'_, Hash2Protocol> {
    fn hash<H: HashAlgorithm>(&self, message: &[u8]) -> Result<EfiHash2Output> {
        let mut output = EfiHash2Output::default();
        // SAFETY:
        // `self.interface()?` guarantees self.interface is non-null and points to a valid object
        // `self.interface` is an input parameter and will not be retained. It outlives the call.
        // `message` is an input parameter and will not be retained. It outlives the call.
        // `output` is an output parameter and will not be retained. It outlives the call.
        unsafe {
            efi_call!(
                self.interface()?.hash,
                self.interface,
                &H::GUID,
                message.as_ptr(),
                message.len(),
                &mut output
            )?;
        }
        Ok(output)
    }

    fn hash_init<H: HashAlgorithm>(&self) -> Result<()> {
        // SAFETY:
        // `self.interface()?` guarantees self.interface is non-null and points to a valid object
        // `self.interface` is an input parameter and will not be retained. It outlives the call.
        unsafe { efi_call!(self.interface()?.hash_init, self.interface, &H::GUID) }
    }

    fn hash_update(&self, message: &[u8]) -> Result<()> {
        // SAFETY:
        // `self.interface()?` guarantees self.interface is non-null and points to a valid object
        // `self.interface` is an input parameter and will not be retained. It outlives the call.
        // `message` is an input parameter and will not be retained. It outlives the call.
        unsafe {
            efi_call!(
                self.interface()?.hash_update,
                self.interface,
                message.as_ptr(),
                message.len()
            )
        }
    }

    fn hash_final(&self) -> Result<EfiHash2Output> {
        let mut output = EfiHash2Output::default();
        // SAFETY:
        // `self.interface()?` guarantees self.interface is non-null and points to a valid object
        // `self.interface` is an input parameter and will not be retained. It outlives the call.
        // `output` is an output parameter and will not be retained. It outlives the call.
        unsafe {
            efi_call!(self.interface()?.hash_final, self.interface, &mut output)?;
        }
        Ok(output)
    }
}

// Service Binding Protocol used to create instances of the Hash2Protocol.
//
// See https://uefi.org/specs/UEFI/2.11/37_Secure_Technologies.html#efi-hash2-service-binding-protocol
// for more infformation.
struct Hash2ServiceBindingProtocol;

impl ServiceBindingProtocolInfo for Hash2ServiceBindingProtocol {
    const GUID: EfiGuid =
        EfiGuid::new(0xda836f8d, 0x217f, 0x4ca0, [0x99, 0xc2, 0x1c, 0xa4, 0xe1, 0x60, 0x77, 0xea]);

    type ChildProtocol = Hash2Protocol;
}

/// Hashes the message and returns the digest.
pub fn hash<H: HashAlgorithm>(entry: &EfiEntry, message: &[u8]) -> Result<H::DigestType> {
    ProtocolBinder::<Hash2ServiceBindingProtocol>::new(entry)?
        .child_protocol()
        .hash::<H>(message)
        // SAFETY:
        // * The hash method was just called with the corresponding algorithm,
        //   and the message digest union has been zero-initialized so all bytes are valid.
        // * It is the responsibility of `H::digest` to return the correct union field.
        .map(|d| unsafe { H::digest(d) })
}

/// Interface for incremental hashing.
pub struct Hasher<'a, H: HashAlgorithm> {
    binder: ProtocolBinder<'a, Hash2ServiceBindingProtocol>,
    phantom: PhantomData<H>,
}

impl<'a, H: HashAlgorithm> Hasher<'a, H> {
    /// Instantiates a new `Hasher`.
    pub fn new(entry: &'a EfiEntry) -> Result<Self> {
        let binder = ProtocolBinder::new(entry)?;
        binder.child_protocol().hash_init::<H>()?;

        Ok(Self { binder, phantom: PhantomData })
    }

    /// Incorporates `message` into the digest.
    pub fn update(&mut self, message: &[u8]) -> Result<()> {
        self.binder.child_protocol().hash_update(message)
    }

    /// Finalizes the hash and returns the digest.
    pub fn finalize(self) -> Result<H::DigestType> {
        // SAFETY:
        // * This protocol instance is under the control of the hasher.
        // * `self` has called `hash_init` with `H::GUID`.
        // * In `hash_final`, the digest is zero initialized, so all bytes are valid.
        // * It is the responsibility of `H::digest` to return the right union field.
        self.binder.child_protocol().hash_final().map(|d| unsafe { H::digest(d) })
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::protocol::hash2::Hash2ServiceBindingProtocol;
    use crate::protocol::{
        service_binding::test::{
            create_child, destroy_child, reinitialized_service_binding_call_traces,
            service_binding_call_traces,
        },
        ProtocolInfo,
    };
    use crate::test::*;
    use crate::DeviceHandle;
    use efi_types::{
        EfiGuid, EfiHash2Output, EfiHash2Protocol, EfiServiceBindingProtocol, EfiSha256Hash2,
        EfiStatus, EFI_STATUS_SUCCESS,
    };
    use std::collections::VecDeque;

    extern "efiapi" fn hash_func(
        _: *const EfiHash2Protocol,
        _: *const EfiGuid,
        _: *const u8,
        _: usize,
        _: *mut EfiHash2Output,
    ) -> EfiStatus {
        EFI_STATUS_SUCCESS
    }

    extern "efiapi" fn hash_init(_: *const EfiHash2Protocol, _: *const EfiGuid) -> EfiStatus {
        EFI_STATUS_SUCCESS
    }

    extern "efiapi" fn hash_update(
        _: *const EfiHash2Protocol,
        _: *const u8,
        _: usize,
    ) -> EfiStatus {
        EFI_STATUS_SUCCESS
    }

    extern "efiapi" fn hash_final(_: *const EfiHash2Protocol, _: *mut EfiHash2Output) -> EfiStatus {
        EFI_STATUS_SUCCESS
    }

    #[test]
    fn test_hash() {
        run_test(|image_handle, systab_ptr| {
            let efi_entry = EfiEntry { image_handle, systab_ptr };
            let mut handles = [DeviceHandle(1 as *mut _)];

            let mut h2_sp = EfiServiceBindingProtocol {
                create_child: Some(create_child),
                destroy_child: Some(destroy_child),
            };

            let mut h2_p = EfiHash2Protocol { hash: Some(hash_func), ..Default::default() };

            efi_call_traces().with(|traces| {
                let mut traces = traces.borrow_mut();
                traces.locate_handle_buffer_trace.outputs =
                    VecDeque::from([(handles.len(), handles.as_mut_ptr())]);

                traces.open_protocol_trace.outputs =
                    VecDeque::from([(as_efi_handle(&mut h2_sp), EFI_STATUS_SUCCESS)]);

                traces.handle_protocol_trace.outputs.push_back(&mut h2_p as *mut _ as *mut _);
            });

            reinitialized_service_binding_call_traces().with(|traces| {
                let mut traces = traces.borrow_mut();

                traces.create_child_trace.outputs =
                    VecDeque::from([(2 as *mut _, EFI_STATUS_SUCCESS)]);
            });

            // New scope to trigger cleanup.
            {
                let digest = hash::<Sha256>(&efi_entry, &[]).unwrap();
                assert_eq!(digest, EfiSha256Hash2::default());
            }

            efi_call_traces().with(|traces| {
                let traces = traces.borrow();

                assert_eq!(
                    traces.open_protocol_trace.inputs,
                    [(
                        DeviceHandle(1 as *mut _),
                        <Hash2ServiceBindingProtocol as ProtocolInfo>::GUID,
                        image_handle
                    ),]
                );
            });

            service_binding_call_traces().with(|traces| {
                let traces = traces.borrow();

                assert_eq!(traces.destroy_child_trace.inputs, [(2 as *mut _)]);
            })
        });
    }

    #[test]
    fn test_hasher() {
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
                    VecDeque::from([((2 as *mut _), EFI_STATUS_SUCCESS)]);
            });

            // New scope to trigger cleanup.
            {
                let mut hasher = Hasher::<Sha256>::new(&efi_entry).unwrap();
                hasher.update(&[]).unwrap();
                assert_eq!(
                    hasher.finalize().unwrap(),
                    <Sha256 as HashAlgorithm>::DigestType::default()
                );
            }

            efi_call_traces().with(|traces| {
                let traces = traces.borrow();

                assert_eq!(
                    traces.open_protocol_trace.inputs,
                    [(
                        DeviceHandle(1 as *mut _),
                        <Hash2ServiceBindingProtocol as ProtocolInfo>::GUID,
                        image_handle
                    ),]
                );
            });

            service_binding_call_traces().with(|traces| {
                let traces = traces.borrow();

                assert_eq!(traces.destroy_child_trace.inputs, [(2 as *mut _)]);
            })
        });
    }
}
