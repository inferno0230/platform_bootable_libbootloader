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

// https://stackoverflow.com/questions/41081240/idiomatic-callbacks-in-rust
// should we use traits for this? or optional/box FnMut?
//
/* TODO needed callbacks:
missing:
- validate_public_key_for_partition: None,
- sha calc
- key management => atx extension in callback =>  atx_ops: ptr::null_mut(), // TODO: support optional ATX.
*/
// trait Ops {} // Ops trait from AVB library, TODO(sergiip) add proper dependency.
/// Trait that defines callbacks that can be provided to Gbl.
pub trait GblOps: Ops + Debug {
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
    fn validate_vbmeta_public_key(
        &mut self,
        public_key: &[u8],
        public_key_metadata: Option<&[u8]>,
    ) -> AvbResult<bool> {
        Err(IoError::NotImplemented)
    }

    fn read_from_partition(
        &mut self,
        partition: &CStr,
        offset: i64,
        buffer: &mut [u8],
    ) -> AvbResult<usize> {
        Err(IoError::NotImplemented)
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
