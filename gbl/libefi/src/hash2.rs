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

//! Ergonomic wrapper APIs around `EFI_HASH2_PROTOCOL`.

use crate::{
    protocol::{hash2::Hash2ServiceBindingProtocol, service_binding::ProtocolBinder},
    EfiEntry,
};
use core::marker::PhantomData;
use liberror::Result;

pub use crate::protocol::hash2::{HashAlgorithm, Sha1, Sha256, Sha512};

/// Hashes the message and returns the digest.
pub fn hash<H: HashAlgorithm>(entry: &EfiEntry, message: &[u8]) -> Result<H::Output> {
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
    pub fn finalize(self) -> Result<H::Output> {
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
                    [(DeviceHandle(1 as *mut _), Hash2ServiceBindingProtocol::GUID, image_handle),]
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
                    <Sha256 as HashAlgorithm>::Output::default()
                );
            }

            efi_call_traces().with(|traces| {
                let traces = traces.borrow();

                assert_eq!(
                    traces.open_protocol_trace.inputs,
                    [(DeviceHandle(1 as *mut _), Hash2ServiceBindingProtocol::GUID, image_handle),]
                );
            });

            service_binding_call_traces().with(|traces| {
                let traces = traces.borrow();

                assert_eq!(traces.destroy_child_trace.inputs, [(2 as *mut _)]);
            })
        });
    }
}
