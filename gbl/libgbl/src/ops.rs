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

// TODO(sergiip) move digest to separate file

//! GblOps trait that defines GBL callbacks.
//!
#[cfg(feature = "alloc")]
extern crate alloc;
extern crate ring;

use crate::error::{Error, Result};
use avb::{IoError, Ops, PublicKeyForPartitionInfo};
use core::{ffi::CStr, fmt::Debug};
use ring::digest::Algorithm;

#[cfg(feature = "alloc")]
use alloc::ffi::CString;

/// TODO(sergiip) Placeholder. Use result type from `avb` when it is stable and public
pub type AvbResult<T> = core::result::Result<T, IoError>;

// TODO(sergiip) make digest interface similar to external/rust/crates/ring/src/digest.rs
// use it as default implementation?

/// TODO(sergiip) Context for digest operations. Only needed if interface needs to be parallelizable.
pub type DigestContext = usize;

/// Digest output trait that return algorithm and ref to the value
pub trait NewDigest: AsRef<[u8]> {
    /// Get digest algorithm
    fn algorithm(&self) -> &'static Algorithm;
}

/// Context trait that implements digesting
pub trait Context<T: NewDigest> {
    /// Create [Context] object
    fn new(algorithm: &'static Algorithm) -> Self
    where
        Self: Sized;

    /// Process next block of data
    fn update(&mut self, input: &[u8]);

    /// Finalise hashing and return digest value.
    ///
    /// Context is consumed to prevent reusing.
    fn finish(self) -> T;

    /// The algorithm that this context is using.
    fn algorithm(&self) -> &'static Algorithm;
}

// TODO(sergiip) this type length is algo specific check what we can do
/// Digest result value
pub type DigestValue<'a> = &'a [u8];

// TODO(sergiip) Should this be paralelisable? If yes we need context. Or maybe even return object?
/// Digest interface. Sha256 or Sha512.
///
/// Optional implementation that can be provided by user.
/// If not provided default slow implementation will be used.
pub trait Digest {
    /// Init algorithm that should be used to digest data.
    ///
    /// If implementation is not provided function should return
    /// `Err(Error::NotImplemented)`
    ///
    /// # Arguments
    ///
    /// * algorithm - requested [ring::digest::Algorithm]
    ///
    /// # Returns
    ///
    /// `DigestContext` - on success. This context should be passed to `update` and `finalize`.
    /// `Err(Error)` - on failure.
    fn init(&mut self, algorithm: Algorithm) -> Result<DigestContext>;

    /// Process next portion of data for the digest.
    ///
    /// If implementation is not provided function should return
    /// `Err(Error::NotImplemented)`
    ///
    /// # Arguments
    ///
    /// * context - context returned from `init()`
    /// * data - block of data to be processed
    ///
    /// # Returns
    ///
    /// `Ok()` - on success
    /// `Err(Error)` - on failure.
    fn update(&mut self, context: &mut DigestContext, data: &[u8]) -> Result<()>;

    /// Finalise digest computation.
    ///
    /// If implementation is not provided function should return
    /// `Err(Error::NotImplemented)`
    ///
    /// # Arguments
    ///
    /// * context - context returned from `init()`
    ///
    /// # Returns
    ///
    /// `Ok(DigestValue)` - on success. Calculated digest value.
    /// `Err(Error)` - on failure.
    fn finalize(&mut self, context: &mut DigestContext) -> Result<DigestValue>;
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
    // TODO use nevertype when it is stable https://github.com/serde-rs/serde/issues/812
    /// Callback for when fastboot mode is requested.
    fn do_fastboot(&self) -> Result<()> {
        Err(Error::NotImplemented)
    }

    /// TODO placeholder interface for Gbl specific callbacks that uses alloc.
    #[cfg(feature = "alloc")]
    fn gbl_alloc_extra_action(&mut self, s: &str) -> Result<()>;
}

/// Software implementation of Digest
struct SwContext {
    ring_context: ring::digest::Context,
}

struct SwDigest {
    ring_digest: ring::digest::Digest,
}
impl AsRef<[u8]> for SwDigest {
    fn as_ref(&self) -> &[u8] {
        self.ring_digest.as_ref()
    }
}
impl NewDigest for SwDigest {
    fn algorithm(&self) -> &'static Algorithm {
        self.ring_digest.algorithm()
    }
}

impl Context<SwDigest> for SwContext {
    fn new(algorithm: &'static Algorithm) -> Self
    where
        Self: Sized,
    {
        Self { ring_context: ring::digest::Context::new(algorithm) }
    }

    fn update(&mut self, input: &[u8]) {
        self.ring_context.update(input)
    }

    fn finish(self) -> SwDigest {
        SwDigest { ring_digest: self.ring_context.finish() }
    }

    fn algorithm(&self) -> &'static Algorithm {
        self.ring_context.algorithm()
    }
}

impl dyn GblOps {
    /// Create object for hashing
    fn new_digest(&self, algorithm: &'static Algorithm) -> impl Context<SwDigest> {
        SwContext::new(algorithm)
    }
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
    fn get_size_of_partition(&mut self, partition: &CStr) -> AvbResult<u64> {
        Err(IoError::NotImplemented)
    }
    fn read_persistent_value(&mut self, name: &CStr, value: &mut [u8]) -> AvbResult<usize> {
        Err(IoError::NotImplemented)
    }
    fn write_persistent_value(&mut self, name: &CStr, value: &[u8]) -> AvbResult<()> {
        Err(IoError::NotImplemented)
    }
    fn erase_persistent_value(&mut self, name: &CStr) -> AvbResult<()> {
        Err(IoError::NotImplemented)
    }
    fn validate_public_key_for_partition(
        &mut self,
        partition: &CStr,
        public_key: &[u8],
        public_key_metadata: Option<&[u8]>,
    ) -> AvbResult<PublicKeyForPartitionInfo> {
        Err(IoError::NotImplemented)
    }
}

impl Digest for DefaultGblOps {
    fn init(&mut self, algorithm: Algorithm) -> Result<DigestContext> {
        Err(Error::NotImplemented)
    }
    fn update(&mut self, context: &mut DigestContext, data: &[u8]) -> Result<()> {
        Err(Error::NotImplemented)
    }
    fn finalize(&mut self, context: &mut DigestContext) -> Result<DigestValue> {
        Err(Error::NotImplemented)
    }
}

impl GblOps for DefaultGblOps {
    #[cfg(feature = "alloc")]
    fn gbl_alloc_extra_action(&mut self, s: &str) -> Result<()> {
        let _c_string = CString::new(s);
        Err(Error::Error)
    }
}

/// Default callback implementation for Gbl.
/// Most functions return error and not really implemented.
pub static mut DEFAULT_OPS: DefaultGblOps = DefaultGblOps {};
