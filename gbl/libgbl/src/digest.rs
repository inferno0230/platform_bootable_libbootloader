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

//! GBL Digest trait that defines interface for hash computation.
//!

// TODO(sergiip) SW implementation should be behind feature

extern crate ring;
use crate::error::Result;
pub use ring::digest::Algorithm;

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

/// Software implementation of Digest
pub struct SwContext {
    ring_context: ring::digest::Context,
}

pub struct SwDigest {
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
