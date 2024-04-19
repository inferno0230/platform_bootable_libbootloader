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

use crate::error::Result;
use core::ffi::CStr;
use gbl_storage::{AsBlockDevice, AsMultiBlockDevices, GPT_NAME_LEN_U16};
use safemath::SafeNum;

pub const GPT_NAME_LEN_U8: usize = GPT_NAME_LEN_U16 * 2;

/// `GblPartitionName` wraps a buffer containing a C strings representing a GPT partition nname.
#[repr(transparent)]
#[derive(Copy, Clone, Debug)]
pub struct GblPartitionName([u8; GPT_NAME_LEN_U8]);

impl GblPartitionName {
    /// Parses to a C string.
    pub fn to_str(&self) -> &str {
        CStr::from_bytes_until_nul(&self.0[..]).unwrap().to_str().unwrap()
    }

    /// Creates a new instance from a string.
    ///
    /// Returns None if the string exceeds maximum GPT name length.
    pub fn from_str(name: &str) -> Option<Self> {
        let mut buf = [0u8; GPT_NAME_LEN_U16 * 2];
        buf.get_mut(..name.len())?.clone_from_slice(name.as_bytes());
        Some(Self(buf))
    }
}

/// `GblPartition` represents a subwindow of a GPT partition or raw block device.
#[derive(Copy, Clone, Debug)]
pub struct GblPartition {
    /// Block device ID,
    pub blk_id: u64,
    /// Name of the GPT partition. If none, it represents the entire block device.
    pub gpt_part: Option<GblPartitionName>,
    /// Starting offset of the subwindow.
    pub window_start: u64,
    /// Size of the subwindow
    pub window_size: u64,
}

/// `GblPartitionIo`  provides read/write/size methods for a subwindow of a GPT partition or raw block
/// device.
pub(crate) struct GblPartitionIo<'a> {
    pub(crate) part: GblPartition,
    pub(crate) devs: &'a mut dyn AsMultiBlockDevices,
}

impl GblPartitionIo<'_> {
    /// Reads from the GBL Fastboot partition.
    pub fn read(&mut self, offset: u64, out: &mut [u8]) -> Result<()> {
        let offset = (SafeNum::from(offset) + self.part.window_start).try_into()?;
        let mut dev = (&mut self.devs).get(self.part.blk_id)?;
        Ok(match self.part.gpt_part.as_ref().map(|v| v.to_str()) {
            None => dev.read(offset, out),
            Some(v) => dev.read_gpt_partition(v, offset, out),
        }?)
    }

    /// Writes to the GBL Fastboot partition.
    pub fn write(&mut self, offset: u64, data: &mut [u8]) -> Result<()> {
        let offset = (SafeNum::from(offset) + self.part.window_start).try_into()?;
        let mut dev = (&mut self.devs).get(self.part.blk_id)?;
        Ok(match self.part.gpt_part.as_ref().map(|v| v.to_str()) {
            None => dev.write(offset, data),
            Some(v) => dev.write_gpt_partition_mut(v, offset, data),
        }?)
    }

    /// Returns the size of the GBL Fastboot partition.
    pub fn size(&mut self) -> u64 {
        self.part.window_size
    }
}
