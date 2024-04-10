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

//! GblOps trait that defines GBL callbacks.
//!
#[cfg(feature = "alloc")]
extern crate alloc;
#[cfg(test)]
extern crate static_assertions;

use crate::digest::{Algorithm, Context};
use crate::error::{Error, Result as GblResult};
#[cfg(feature = "sw_digest")]
use crate::sw_digest::SwContext;
#[cfg(feature = "alloc")]
use alloc::ffi::CString;
use core::{
    fmt::{Debug, Write},
    ptr::NonNull,
    result::Result,
};
use gbl_storage::{
    required_scratch_size, AsBlockDevice, AsMultiBlockDevices, BlockDevice, BlockIo,
};
use spin::rwlock::RwLock;

use super::slots;

/// `AndroidBootImages` contains references to loaded images for booting Android.
pub struct AndroidBootImages<'a> {
    pub kernel: &'a mut [u8],
    pub ramdisk: &'a mut [u8],
    pub fdt: &'a mut [u8],
}

/// `AndroidBootImages` contains references to loaded images for booting Zircon.
pub struct ZirconBootImages<'a> {
    pub zbi_kernel: &'a mut [u8],
    pub zbi_items: &'a mut [u8],
}

/// `BootImages` contains images for booting Android/Zircon kernel.
pub enum BootImages<'a> {
    Android(AndroidBootImages<'a>),
    Zircon(ZirconBootImages<'a>),
}

// https://stackoverflow.com/questions/41081240/idiomatic-callbacks-in-rust
// should we use traits for this? or optional/box FnMut?
//
/* TODO: b/312612203 - needed callbacks:
missing:
- validate_public_key_for_partition: None,
- key management => atx extension in callback =>  atx_ops: ptr::null_mut(), // support optional ATX.
*/
/// Trait that defines callbacks that can be provided to Gbl.
pub trait GblOps {
    /// Digest context type
    type Context: Context;

    /// Returns a UTF8 string description of the most recent error that occured in the backend.
    ///
    /// The method is used by GBL to provide useful information when it runs into error from the
    /// the backend.
    ///
    /// GBL doesn't distinguish between or have any logic that depends on specific sub-types of user
    /// errors other than for logging. Thus it is up to the implementation to decide how errors are
    /// represented and maintained.
    fn last_err_description(&self) -> &str;

    /// Iterates block devices on the platform.
    ///
    /// For each block device, implementation should call `f` with its 1) `BlockIo` trait
    /// implementation, 2) a unique u64 ID and 3) maximum number of gpt entries. If the maximum
    /// entries is 0, it is considered that the block should not use GPT.
    ///
    /// Implementation can return early if `f` returns true, any subsequent invoke will be noop.
    ///
    /// The list of block devices and visit order should remain the same for the life time of the
    /// object that implements this trait. When this fails to meet, error should be returned.
    fn visit_block_devices(
        &mut self,
        f: &mut dyn FnMut(&mut dyn BlockIo, u64, u64) -> bool,
    ) -> Result<(), ()>;

    /// Prints a UTF8 character to the platform console.
    fn console_put_char(&mut self, ch: u8) -> Result<(), ()>;

    /// Reads a UTF8 character from the platform console.
    ///
    /// This method is mainly used to abort boot process and drop into Fastboot mode via
    /// 'f' key press.
    fn console_get_char(&mut self) -> Result<Option<u8>, ()>;

    /// Platform specific kernel boot implementation.
    ///
    /// Implementation is not expected to return on success.
    fn boot(&mut self, boot_images: BootImages) -> Result<(), ()>;

    /// Create digest object to use for hash computations.
    ///
    /// Context interface allows to update value adding more data to process.
    /// # Arguments
    ///
    /// * algorithm - algorithm to use for hash computation.
    fn new_digest(&self, algorithm: Algorithm) -> Self::Context {
        Context::new(algorithm)
    }

    /// Calculate digest of provided data with requested algorithm. Single use unlike [new_digest]
    /// flow.
    fn digest(&self, algorithm: Algorithm, data: &[u8]) -> <Self::Context as Context>::Digest {
        let mut ctx = self.new_digest(algorithm);
        ctx.update(data);
        ctx.finish()
    }

    /// Callback for when fastboot mode is requested.
    // Nevertype could be used here when it is stable https://github.com/serde-rs/serde/issues/812
    fn do_fastboot<B: gbl_storage::AsBlockDevice>(
        &self,
        cursor: &mut slots::Cursor<B, impl slots::Manager>,
    ) -> GblResult<()> {
        Err(Error::NotImplemented.into())
    }

    /// TODO: b/312607649 - placeholder interface for Gbl specific callbacks that uses alloc.
    #[cfg(feature = "alloc")]
    fn gbl_alloc_extra_action(&mut self, s: &str) -> GblResult<()> {
        let _c_string = CString::new(s);
        Err(Error::NotImplemented.into())
    }

    /// Load and initialize a slot manager and return a cursor over the manager on success.
    fn load_slot_interface<'b, B: gbl_storage::AsBlockDevice, M: slots::Manager>(
        &mut self,
        block_device: &'b mut B,
        boot_token: slots::BootToken,
    ) -> GblResult<slots::Cursor<'b, B, M>> {
        Err(Error::OperationProhibited.into())
    }
}

/// `GblOpsShared` wraps a `&mut GblOps` in a `spin::RwLock`.
///
/// `GblOps` contains interfaces for multiple distinct functionalities and may need to be borrowed
/// by multiple APIs/component such as storage, AVB ops, Fastboot USB/TCP transport etc. Wrapping
/// it with `RwLock` allows shared reference to it with exclusive mutable access enforced at run
/// time. Specifically this allows multiple components/libraries APIs to hold references to it
/// while still allowing mutable access, making integration easier. (An alternative is `RefCell`.
/// But it is not compatible in multi-threaded context due to no Send/Sync implementation, which
/// can be a problem in the future if we need multi-thread support.)
///
/// `GblOpsShared` provides APIs that wrap methods from `GblOps` and internally handles lock/unlock.
/// This makes sure that each method is atomic from the caller's perspective and usage should not
/// cause deadlock.
pub struct GblOpsShared<'a, T: GblOps>(RwLock<&'a mut T>);

impl<'a, T: GblOps> GblOpsShared<'a, T> {
    /// Creates a new instance.
    pub fn new(ops: &'a mut T) -> Self {
        Self(RwLock::new(ops))
    }

    /// Maps backend error to `Error::GblOpsError`
    fn map_err<V, E>(val: Result<V, E>) -> GblResult<V> {
        Ok(val.map_err(|_| Error::GblOpsError)?)
    }

    /// Logs the most recent error to the platform console.
    pub fn log_last_err(&self) -> GblResult<()> {
        let mut ops = self.0.write();
        let len = ops.last_err_description().len();
        for i in 0..len {
            let ch = ops.last_err_description().as_bytes()[i];
            Self::map_err(ops.console_put_char(ch))?;
        }
        Ok(())
    }

    /// Wrapper of `GblOps::console_put_char`.
    pub fn console_put_char(&self, ch: u8) -> GblResult<()> {
        Self::map_err(self.0.write().console_put_char(ch))
    }

    /// Wrapper of `GblOps::console_get_char`.
    pub fn console_get_char(&self) -> GblResult<Option<u8>> {
        Self::map_err(self.0.write().console_get_char())
    }

    /// Wrapper of `GblOps::boot`.
    pub fn boot(&self, boot_images: BootImages) -> GblResult<()> {
        Self::map_err(self.0.write().boot(boot_images))
    }

    /// Wrapper of `GblOps::do_fastboot`.
    pub fn do_fastboot<B: gbl_storage::AsBlockDevice>(
        &self,
        cursor: &mut slots::Cursor<B, impl slots::Manager>,
    ) -> GblResult<()> {
        self.0.write().do_fastboot(cursor)
    }

    /// Wrapper of `load_slot_interface`.
    pub fn load_slot_interface<'b, B: gbl_storage::AsBlockDevice, M: slots::Manager>(
        &mut self,
        block_device: &'b mut B,
        boot_token: slots::BootToken,
    ) -> GblResult<slots::Cursor<'b, B, M>> {
        let mut ops = self.0.write();
        Ok(ops.load_slot_interface(block_device, boot_token)?)
    }

    /// Computes the sum of required scratch size for all block devices.
    pub fn required_scratch_size(&self) -> GblResult<usize> {
        let mut total = 0usize;
        let mut res = Ok(());
        Self::map_err(self.0.write().visit_block_devices(&mut |io, id, max_gpt_entries| {
            res = (|| {
                let scratch_size = required_scratch_size(io, max_gpt_entries)?;
                total = total.checked_add(scratch_size).ok_or(Error::GblOpsError)?;
                Ok(())
            })();
            res.is_err()
        }))?;
        res.map(|_| total)
    }
}

impl<T: GblOps> Write for GblOpsShared<'_, T> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let mut ops = self.0.write();
        for ch in s.as_bytes() {
            ops.console_put_char(*ch).map_err(|_| core::fmt::Error {})?;
        }
        Ok(())
    }
}

/// `GblMultiBlockDevices` takes a reference to `GblOpsShared` and implements `AsMultiBlockDevices`.
pub(crate) struct GblMultiBlockDevices<'a, 'b, T: GblOps> {
    ops: &'b GblOpsShared<'a, T>,
    scratch: &'b mut [u8],
}

impl<'a, 'b, T: GblOps> GblMultiBlockDevices<'a, 'b, T> {
    /// Create a new instance with user provided scratch buffer.
    ///
    /// # Args
    ///
    /// * `ops`: A reference to a `GblOpsShared`,
    /// * `scratch`: A scratch buffer.
    ///
    /// # Returns
    ///
    /// Returns a new instance and the trailing unused part of the input scratch buffer.
    pub fn new(
        ops: &'b GblOpsShared<'a, T>,
        scratch: &'b mut [u8],
    ) -> GblResult<(Self, &'b mut [u8])> {
        let total_scratch_size = ops.required_scratch_size()?;
        let (scratch, remaining) = scratch.split_at_mut(total_scratch_size);
        Ok((Self { ops: ops, scratch: scratch }, remaining))
    }
}

impl<T: GblOps> AsMultiBlockDevices for GblMultiBlockDevices<'_, '_, T> {
    fn for_each_until(
        &mut self,
        f: &mut dyn FnMut(&mut dyn AsBlockDevice, u64) -> bool,
    ) -> core::result::Result<(), ()> {
        let mut scratch_offset = 0;
        self.ops.0.write().visit_block_devices(&mut |io, id, max_gpt_entries| {
            // Not expected to fail as `Self::new()` should have checked any overflow.
            let scratch_size = required_scratch_size(io, max_gpt_entries).unwrap();
            let scratch = &mut self.scratch[scratch_offset..][..scratch_size];
            scratch_offset = scratch_offset.checked_add(scratch_size).unwrap();
            f(&mut BlockDevice::new(io, scratch, max_gpt_entries), id)
        })
    }
}

/// Default [GblOps] implementation that returns errors and does nothing.
#[derive(Debug)]
pub struct DefaultGblOps {}

#[cfg(feature = "sw_digest")]
impl GblOps for DefaultGblOps {
    type Context = SwContext;
}

#[cfg(test)]
static_assertions::const_assert_eq!(core::mem::size_of::<DefaultGblOps>(), 0);
impl DefaultGblOps {
    /// Create new DefaultGblOps object
    pub fn new() -> &'static mut Self {
        let mut ptr: NonNull<Self> = NonNull::dangling();
        // SAFETY: Self is a ZST, asserted above, and ptr is appropriately aligned and nonzero by
        // NonNull::dangling()
        unsafe { ptr.as_mut() }
    }
}
