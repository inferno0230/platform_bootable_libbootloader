// Copyright 2022, The Android Open Source Project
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

//! GblOps trait that defines GBL callbacks.
//!
#[cfg(feature = "alloc")]
extern crate alloc;

use crate::error::{GblError, GblResult};
use avb::{IoError, Ops};
use core::{ffi::CStr, fmt::Debug};

#[cfg(feature = "alloc")]
use alloc::ffi::CString;

/// TODO(sergiip) Placeholder. Use result type from `avb` when it is stable and public
pub type AvbResult<T> = core::result::Result<T, IoError>;

// TODO(sergiip) make digest interface similar to external/rust/crates/ring/src/digest.rs
// use it as default implementation?

/// TODO(sergiip) Context for digest operations. Only needed if interface needs to be parallelizable.
pub type DigestContext = usize;

// TODO(sergiip) this type length is algo specific check what we can do
/// Digest result value
pub type DigestValue<'a> = &'a [u8];

/// Supported digest algorithms
pub enum DigestAlgorithm {
    /// SHA-256 algorithm
    SHA256,
    /// SHA-512 algorithm
    SHA512,
}

// TODO(sergiip) Should this be paralelisable? If yes we need context. Or maybe even return object?
/// Digest interface. Sha256 or Sha512.
///
/// Optional implementation that can be provided by user.
/// If not provided default slow implementation will be used.
pub trait Digest {
    /// Init algorithm that should be used to digest data.
    ///
    /// If implementation is not provided function should return
    /// `Err(GblError::NotImplemented)`
    ///
    /// # Arguments
    ///
    /// * algorithm - requested [DigestAlgorithm]
    ///
    /// # Returns
    ///
    /// `DigestContext` - on success. This context should be passed to `update` and `finalize`.
    /// `Err(GblError)` - on failure.
    fn init(&mut self, algorithm: DigestAlgorithm) -> GblResult<DigestContext>;

    /// Process next portion of data for the digest.
    ///
    /// If implementation is not provided function should return
    /// `Err(GblError::NotImplemented)`
    ///
    /// # Arguments
    ///
    /// * context - context returned from `init()`
    /// * data - block of data to be processed
    ///
    /// # Returns
    ///
    /// `Ok()` - on success
    /// `Err(GblError)` - on failure.
    fn update(&mut self, context: &mut DigestContext, data: &[u8]) -> GblResult<()>;

    /// Finalise digest computation.
    ///
    /// If implementation is not provided function should return
    /// `Err(GblError::NotImplemented)`
    ///
    /// # Arguments
    ///
    /// * context - context returned from `init()`
    ///
    /// # Returns
    ///
    /// `Ok(DigestValue)` - on success. Calculated digest value.
    /// `Err(GblError)` - on failure.
    fn finalize(&mut self, context: &mut DigestContext) -> GblResult<DigestValue>;
}

// https://stackoverflow.com/questions/41081240/idiomatic-callbacks-in-rust
// should we use traits for this? or optional/box FnMut?
//
/* TODO needed callbacks:
missing:
- validate_public_key_for_partition: None,
- key management => atx extension in callback =>  atx_ops: ptr::null_mut(), // TODO: support optional ATX.
*/
// trait Ops {} // Ops trait from AVB library, TODO(sergiip) add proper dependency.
/// Trait that defines callbacks that can be provided to Gbl.
pub trait GblOps: Ops + Debug + Digest {
    /// TODO placeholder interface for Gbl specific callbacks.
    fn gbl_extra_action(&mut self) -> GblResult<()>;

    /// TODO placeholder interface for Gbl specific callbacks that uses alloc.
    #[cfg(feature = "alloc")]
    fn gbl_alloc_extra_action(&mut self, s: &str) -> GblResult<()>;
}

/// Default [GblOps] implementation that returns errors and does nothing.
#[derive(Debug)]
pub struct DefaultGblOps {}
impl Ops for DefaultGblOps {
    fn validate_vbmeta_public_key(&mut self, _: &[u8], _: Option<&[u8]>) -> AvbResult<bool> {
        Err(IoError::NotImplemented)
    }
    fn read_from_partition(&mut self, _: &CStr, _: i64, _: &mut [u8]) -> AvbResult<usize> {
        Err(IoError::NotImplemented)
    }
    fn read_rollback_index(&mut self, _: usize) -> AvbResult<u64> {
        Err(IoError::NotImplemented)
    }
    fn write_rollback_index(&mut self, _: usize, _: u64) -> AvbResult<()> {
        Err(IoError::NotImplemented)
    }
    fn read_is_device_unlocked(&mut self) -> AvbResult<bool> {
        Err(IoError::NotImplemented)
    }
}
impl Digest for DefaultGblOps {
    fn init(&mut self, algorithm: DigestAlgorithm) -> GblResult<DigestContext> {
        Err(GblError::NotImplemented)
    }
    fn update(&mut self, context: &mut DigestContext, data: &[u8]) -> GblResult<()> {
        Err(GblError::NotImplemented)
    }
    fn finalize(&mut self, context: &mut DigestContext) -> GblResult<DigestValue> {
        Err(GblError::NotImplemented)
    }
}

impl GblOps for DefaultGblOps {
    fn gbl_extra_action(&mut self) -> GblResult<()> {
        Err(GblError::Error)
    }

    #[cfg(feature = "alloc")]
    fn gbl_alloc_extra_action(&mut self, s: &str) -> GblResult<()> {
        let _c_string = CString::new(s);
        Err(GblError::Error)
    }
}

/// Default callback implementation for Gbl.
/// Most functions return error and not really implemented.
pub static DEFAULT_OPS: DefaultGblOps = DefaultGblOps {};
