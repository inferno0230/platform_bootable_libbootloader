// Copyright 2023, The Android Open Source Project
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

#[cfg(feature = "sw_digest")]
extern crate ring;

/// List of supported algorithms
#[derive(Debug, Eq, PartialEq, Clone)]
pub enum Algorithm {
    /// SHA256 algorithm
    SHA256,
    /// SHA512 algorithm
    SHA512,
}

#[cfg(feature = "sw_digest")]
impl From<Algorithm> for &ring::digest::Algorithm {
    fn from(val: Algorithm) -> Self {
        match val {
            Algorithm::SHA256 => &ring::digest::SHA256,
            Algorithm::SHA512 => &ring::digest::SHA512,
        }
    }
}

/// Digest output trait that return algorithm and ref to the value
pub trait Digest: AsRef<[u8]> {
    /// Get digest algorithm
    fn algorithm(&self) -> &Algorithm;
}

/// Context trait that implements digesting.
/// Sha256 or Sha512.
pub trait Context<D: Digest> {
    /// Create [Context] object that can calculate digest with requested algorithm.
    ///
    /// # Arguments
    ///
    /// * algorithm - requested algorithm
    fn new(algorithm: Algorithm) -> Self;

    /// Process next portion of data for the digest.
    ///
    /// # Arguments
    ///
    /// * input - block of data to be processed
    fn update(&mut self, input: &[u8]);

    /// Finalise digest computation.
    ///
    /// Object is consumed to prevent reusing.
    fn finish(self) -> D;

    /// The algorithm that this context is using.
    fn algorithm(&self) -> &Algorithm;
}

/// Software implementation for digest Context
#[cfg(feature = "sw_digest")]
pub struct SwContext {
    algorithm: Algorithm,
    ring_context: ring::digest::Context,
}

#[cfg(feature = "sw_digest")]
impl Context<SwDigest> for SwContext {
    fn new(algorithm: Algorithm) -> Self
    where
        Self: Sized,
    {
        Self {
            algorithm: algorithm.clone(),
            ring_context: ring::digest::Context::new(algorithm.into()),
        }
    }

    fn update(&mut self, input: &[u8]) {
        self.ring_context.update(input)
    }

    fn finish(self) -> SwDigest {
        SwDigest { algorithm: self.algorithm, ring_digest: self.ring_context.finish() }
    }

    fn algorithm(&self) -> &Algorithm {
        &self.algorithm
    }
}

/// Software implementation of Digest.
#[cfg(feature = "sw_digest")]
pub struct SwDigest {
    algorithm: Algorithm,
    ring_digest: ring::digest::Digest,
}

#[cfg(feature = "sw_digest")]
impl AsRef<[u8]> for SwDigest {
    fn as_ref(&self) -> &[u8] {
        self.ring_digest.as_ref()
    }
}

#[cfg(feature = "sw_digest")]
impl Digest for SwDigest {
    fn algorithm(&self) -> &Algorithm {
        &self.algorithm
    }
}

#[cfg(all(test, feature = "sw_digest"))]
mod tests {
    use super::*;

    // Compute digest on provided input using algorithm
    fn digest(algorithm: Algorithm, input: &[u8]) -> SwDigest {
        let mut ctx = SwContext::new(algorithm);
        ctx.update(input);
        ctx.finish()
    }

    #[test]
    fn test_swdigest_sha256() {
        let input = b"abc";
        let expected =
            hex::decode("BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD")
                .unwrap();
        assert_eq!(digest(Algorithm::SHA256, input).as_ref(), expected);
    }

    #[test]
    fn test_swdigest_sha512() {
        assert_eq!(
            digest(Algorithm::SHA512, b"abc").as_ref(),
            hex::decode(concat!(
                "DDAF35A193617ABACC417349AE20413112E6FA4E89A97EA2",
                "0A9EEEE64B55D39A2192992A274FC1A836BA3C23A3FEEBBD",
                "454D4423643CE80E2A9AC94FA54CA49F",
            ))
            .unwrap()
        );
    }

    #[test]
    fn test_swdigest_sha_partial() {
        let input = b"abc";
        let expected =
            hex::decode("BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD")
                .unwrap();

        let mut ctx = SwContext::new(Algorithm::SHA256);
        for i in input.chunks(input.len()) {
            ctx.update(i);
        }

        assert_eq!(ctx.finish().as_ref(), expected);
    }
}
