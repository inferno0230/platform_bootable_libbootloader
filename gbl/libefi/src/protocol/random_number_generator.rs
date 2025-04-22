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
use crate::protocol::{Protocol, ProtocolInfo};
use core::mem::MaybeUninit;
use efi_types::{EfiGuid, EfiRngAlgorithm, EfiRngProtocol};
use liberror::{Error, Result};
use zerocopy::FromBytes;

/// Wraps `EFI_RANDOM_NUMBER_GENERATOR_PROTOCOL`
pub struct RandomNumberGeneratorProtocol;

impl ProtocolInfo for RandomNumberGeneratorProtocol {
    type InterfaceType = EfiRngProtocol;

    const GUID: EfiGuid =
        EfiGuid::new(0x3152bca5, 0xeade, 0x433d, [0x86, 0x2e, 0xc0, 0x1c, 0xdc, 0x29, 0x1f, 0x44]);
}

/// Rust enumeration of RNG algorithms.
/// Note: The documentation for EFI_RNG_PROTOCOL indicates that the algorithms listed
/// are optional, not meant to be exhaustive and may be augmented by vendors or other
/// industry standards.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RngAlgorithm {
    /// NIST SP 800-90A Hash DRBG
    Sp80090Hash256,
    /// NIST SP 800-90A HMAC DRBG
    Sp80090Hmac256,
    /// NIST SP 800-90A CTR DRBG
    Sp80090Ctr256,
    /// ANSI X.931 RNG backed by 3DES
    X9313Des,
    /// ANSI X.931 RNG backed by AES
    X931Aes,
    /// Entropy directly from the source
    Raw,
    /// ARM trusted RNG source
    ArmRndr,
}

const SP80090_HASH256: EfiRngAlgorithm = EfiRngAlgorithm::new(
    0xa7af67cb,
    0x603b,
    0x4d42,
    [0xba, 0x21, 0x70, 0xbf, 0xb6, 0x29, 0x3f, 0x96],
);
const SP80090_HMAC256: EfiRngAlgorithm = EfiRngAlgorithm::new(
    0xc5149b43,
    0xae85,
    0x4f53,
    [0x99, 0x82, 0xb9, 0x43, 0x35, 0xd3, 0xa9, 0xe7],
);
const SP80090_CTR256: EfiRngAlgorithm = EfiRngAlgorithm::new(
    0x44f0de6e,
    0x4d8c,
    0x4045,
    [0xa8, 0xc7, 0x4d, 0xd1, 0x68, 0x85, 0x6b, 0x9e],
);
const X931_3DES: EfiRngAlgorithm = EfiRngAlgorithm::new(
    0x63c4785a,
    0xca34,
    0x4012,
    [0xa3, 0xc8, 0x0b, 0x6a, 0x32, 0x4f, 0x55, 0x46],
);
const X931_AES: EfiRngAlgorithm = EfiRngAlgorithm::new(
    0xacd03321,
    0x777e,
    0x4d3d,
    [0xb1, 0xc8, 0x20, 0xcf, 0xd8, 0x88, 0x20, 0xc9],
);
const RAW: EfiRngAlgorithm = EfiRngAlgorithm::new(
    0xe43176d7,
    0xb6e8,
    0x4827,
    [0xb7, 0x84, 0x7f, 0xfd, 0xc4, 0xb6, 0x85, 0x61],
);
const ARM_RNDR: EfiRngAlgorithm = EfiRngAlgorithm::new(
    0x43d2fde3,
    0x9d4e,
    0x4d79,
    [0x02, 0x96, 0xa8, 0x9b, 0xca, 0x78, 0x08, 0x41],
);

impl From<RngAlgorithm> for EfiRngAlgorithm {
    fn from(rng_algo: RngAlgorithm) -> Self {
        match rng_algo {
            RngAlgorithm::Sp80090Hash256 => SP80090_HASH256,
            RngAlgorithm::Sp80090Hmac256 => SP80090_HMAC256,
            RngAlgorithm::Sp80090Ctr256 => SP80090_CTR256,
            RngAlgorithm::X9313Des => X931_3DES,
            RngAlgorithm::X931Aes => X931_AES,
            RngAlgorithm::Raw => RAW,
            RngAlgorithm::ArmRndr => ARM_RNDR,
        }
    }
}

impl TryFrom<EfiRngAlgorithm> for RngAlgorithm {
    type Error = Error;

    fn try_from(efi_rng_algo: EfiRngAlgorithm) -> Result<Self> {
        // Note: the implementation is free to define additional algorithms,
        // but there is no way to determine what any of them are.
        // Just ignore anything that we don't recognize.
        match efi_rng_algo {
            SP80090_HASH256 => Ok(Self::Sp80090Hash256),
            SP80090_HMAC256 => Ok(Self::Sp80090Hmac256),
            SP80090_CTR256 => Ok(Self::Sp80090Ctr256),
            X931_3DES => Ok(Self::X9313Des),
            X931_AES => Ok(Self::X931Aes),
            RAW => Ok(Self::Raw),
            ARM_RNDR => Ok(Self::ArmRndr),
            _ => Err(Error::InvalidInput),
        }
    }
}

impl Protocol<'_, RandomNumberGeneratorProtocol> {
    /// Wrapper of `EFI_RANDOM_NUMBER_GENERATOR_PROTOCOL.get_info()`
    pub fn get_info(&self, rng_algorithms: &mut [RngAlgorithm]) -> Result<usize> {
        let mut algos: [EfiRngAlgorithm; 10] = [Default::default(); 10];
        let mut num_algos = core::cmp::min(algos.len(), rng_algorithms.len());

        // SAFETY:
        // `self.interface()?` guarantees self.interface is non-null and points to a valid object
        // established by `Protocol::new()`.
        // `self.interface` is an input parameter and will not be retained. It outlives the call.
        // `num_algos` is an in-out parameter. It is not retained, and it outlives the call.
        // `algos` is an output parameter. It is not retained, is not null, outlives the call,
        // and it points to at least `num_algos` elements.
        unsafe {
            efi_call!(
                @bufsize num_algos,
                self.interface()?.get_info,
                self.interface,
                &mut num_algos,
                algos.as_mut_ptr(),
            )?;
        }

        let valid_algos =
            algos.into_iter().take(num_algos).filter_map(|a| RngAlgorithm::try_from(a).ok());
        num_algos = 0;
        for (rng_algo, efi_algo) in core::iter::zip(rng_algorithms.iter_mut(), valid_algos) {
            *rng_algo = efi_algo;
            num_algos += 1;
        }

        Ok(num_algos)
    }

    /// Wrapper of `EFI_RANDOM_NUMBER_GENERATOR_PROTOCOL.get_rng()`
    pub fn get_rng<T: FromBytes>(&self, rng_algorithm: Option<RngAlgorithm>) -> Result<T> {
        let mut raw = MaybeUninit::<T>::uninit();
        let rng_algorithm = rng_algorithm.map(EfiRngAlgorithm::from);
        let algo = rng_algorithm.map_or(core::ptr::null(), |a| &a);

        // SAFETY:
        // * `self.interface()?` guarantees self.interface is non-null and
        //   points to a valid object established by `Protocol::new()`.
        // * `self.interface` is an input parameter and will not be retained.
        //   It outlives the call.
        // * `algo` is an input parameter.
        //   It is either a valid pointer to `Some(rng_algorithm)` or null.
        //   It is not retained and outlives the call.
        // * `raw` is a non-null output parameter.
        //   It is not retained, outlives the call, and points to size_of::<T>() bytes
        //   that will be written to.
        unsafe {
            efi_call!(
                self.interface()?.get_rng,
                self.interface,
                algo,
                core::mem::size_of_val(&raw),
                raw.as_mut_ptr() as *mut u8,
            )?;
        }

        // SAFETY:
        // * The EFI call succeeded, so some byte pattern was written to `raw`.
        // * Because T: FromBytes, any byte pattern is a valid `T`.
        Ok(unsafe { raw.assume_init() })
    }
}
