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

//! Rust wrapper for `EFI_RANDOM_NUMBER_GENERATOR_PROTOCOL`.

use crate::efi_call;
use crate::protocol::{MaybeVersioned, Protocol, ProtocolInfo};
use core::{
    mem::{size_of, MaybeUninit},
    slice::from_raw_parts_mut,
};
use efi_types::{EfiGuid, EfiRngProtocol};
use liberror::Result;
use zerocopy::FromBytes;

impl MaybeVersioned for EfiRngProtocol {}

/// Wraps `EFI_RANDOM_NUMBER_GENERATOR_PROTOCOL`
pub struct RandomNumberGeneratorProtocol;

impl ProtocolInfo for RandomNumberGeneratorProtocol {
    type InterfaceType = EfiRngProtocol;

    const GUID: EfiGuid =
        EfiGuid::new(0x3152bca5, 0xeade, 0x433d, [0x86, 0x2e, 0xc0, 0x1c, 0xdc, 0x29, 0x1f, 0x44]);
}

/// Requested random number generator algorithm.
pub enum RngAlgorithm {
    /// No specific algorithm is required. Up to FW to decide.
    Default,
    /// Entropy directly from the source, without it going through some deterministic
    /// random bit generator.
    Raw,
}

/// Raw entropy GUID:
/// https://uefi.org/specs/UEFI/2.10/37_Secure_Technologies.html#efi-rng-algorithm-definitions
const RAW_ALGORITHM_GUID: EfiGuid =
    EfiGuid::new(0xe43176d7, 0xb6e8, 0x4827, [0xb7, 0x84, 0x7f, 0xfd, 0xc4, 0xb6, 0x85, 0x61]);

impl Protocol<'_, RandomNumberGeneratorProtocol> {
    /// `get_info` is deliberately not provided. See b/413744208 for details.

    /// Wrapper of `EFI_RANDOM_NUMBER_GENERATOR_PROTOCOL.get_rng()` which fills a
    /// byte slice.
    ///
    /// Note: the `get_rng` protocol method takes an optional `rng_algorithm` arg.
    ///       Algorithm selection is deliberately not supported for simplicity,
    ///       but support is tracked by b/413744208.
    pub fn get_rng_bytes(&self, algorithm: RngAlgorithm, buffer: &mut [u8]) -> Result<()> {
        // SAFETY:
        // * `self.interface_ptr()` points to a valid object
        //   established by `Protocol::new()`.
        // * `self.interface_ptr()` is an input parameter and will not be retained.
        //   It outlives the call.
        // * `rng_algorithm` is optional. Null is a valid value.
        // * `buffer.as_mut_ptr()` is a non-null output parameter.
        //   It is not retained, outlives the call, and points to `buffer.len()` bytes
        //   that will be written to.
        unsafe {
            efi_call!(
                self.interface().get_rng,
                self.interface_ptr(),
                match algorithm {
                    RngAlgorithm::Default => core::ptr::null(),
                    RngAlgorithm::Raw => &RAW_ALGORITHM_GUID as _,
                },
                buffer.len(),
                buffer.as_mut_ptr(),
            )?;
        }
        Ok(())
    }

    /// Wrapper of `EFI_RANDOM_NUMBER_GENERATOR_PROTOCOL.get_rng()`
    ///
    /// Note: the `get_rng` protocol method takes an optional `rng_algorithm` arg.
    ///       Algorithm selection is deliberately not supported for simplicity,
    ///       but support is tracked by b/413744208.
    pub fn get_rng<T: FromBytes>(&self, algorithm: RngAlgorithm) -> Result<T> {
        let mut raw = MaybeUninit::<T>::uninit();
        // SAFETY: `raw` is a valid pointer to a mutable `size_of::<T>()` bytes.
        let buf = unsafe { from_raw_parts_mut(raw.as_mut_ptr() as *mut _, size_of::<T>()) };

        self.get_rng_bytes(algorithm, buf)?;

        // SAFETY:
        // * The EFI call succeeded, so some byte pattern was written to `raw`.
        // * Because T: FromBytes, any byte pattern is a valid `T`.
        Ok(unsafe { raw.assume_init() })
    }
}
