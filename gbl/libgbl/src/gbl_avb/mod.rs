// Copyright 2024, The Android Open Source Project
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

//! GBL AVB implementation.

use crate::{ops::Partition, partition::RawName, GblOps, Result as IntegrationResult};
use arrayvec::ArrayVec;
use avb::IoError;
use avb_bindgen::{AVB_MAX_NUMBER_OF_LOADED_PARTITIONS, AVB_PART_NAME_MAX_SIZE};
use core::ffi::CStr;
use liberror::{Error, Result};

pub(crate) mod ops;
pub mod state;

/// Maximum partition name length supported by libavb.
pub const PARTITION_NAME_MAX_SIZE: usize = AVB_PART_NAME_MAX_SIZE as _;

/// Maximum number of partitions that libavb and GBL can verify.
pub const MAX_PARTITIONS_TO_VERIFY: usize = AVB_MAX_NUMBER_OF_LOADED_PARTITIONS as _;

/// Half of the partitions are reserved for FW-provided entries.
pub const MAX_REQUESTED_PARTITIONS_TO_VERIFY: usize = MAX_PARTITIONS_TO_VERIFY / 2;

/// Array vector capable of storing up to `MAX_PARTITIONS_TO_VERIFY` items.
pub type ArrayMaxParts<T> = ArrayVec<T, MAX_PARTITIONS_TO_VERIFY>;

/// Represents AVB (Android Verified Boot) device status information.
#[derive(Clone, Debug, PartialEq)]
pub struct AvbDeviceStatus {
    /// Indicates if the device is currently in an unlocked state.
    pub is_unlocked: bool,
    /// Indicates if a dm-verity error has been detected.
    pub is_dm_verity_error: bool,
}

/// Represents AVB vbmeta property.
pub struct AvbProperty<'a> {
    /// Name of the source partition.
    pub partition: &'a CStr,
    /// Property key name.
    pub key: &'a CStr,
    /// Property value.
    pub value_with_nul: &'a [u8],
}

/// Represents AVB loaded/verified partition.
pub struct AvbPartition<'a> {
    /// Name of the partition.
    pub name: &'a CStr,
    /// Data of the partition.
    pub data: &'a [u8],
}

/// Partition requested by FW for loading and verification. Contains a name buffer and a
/// flag indicating whether the partition is required.
#[derive(Default)]
pub struct RequestedPartition {
    name_buffer: [u8; PARTITION_NAME_MAX_SIZE],
    /// Indicates the partition is required to be loaded/verified.
    pub required: bool,
}

impl RequestedPartition {
    /// Returns a mutable slice for the partition name.
    pub fn name_buffer_mut(&mut self) -> &mut [u8] {
        // Leaving 2 bytes for libavb to append the slot suffix and 1 byte for null termination.
        const RESERVED_SUFFIX_LEN: usize = 3;

        let name_buffer_len = self.name_buffer.len() - RESERVED_SUFFIX_LEN;
        &mut self.name_buffer[..name_buffer_len]
    }

    /// Returns the partition name as a C-style string.
    pub fn name_cstr(&self) -> Result<&CStr> {
        Ok(CStr::from_bytes_until_nul(&self.name_buffer)?)
    }
}

/// Reads FW-specific partitions to load and verify.
///
/// # Arguments
/// * `ops`: [GblOps] providing device-specific callbacks for reading partitions.
/// * `partitions_to_verify`: Mutable collection where requested partitions will be added
///   along with required flag.
///
/// # Returns
///
/// On success, returns the number of partitions provided by the FW.
pub(crate) fn avb_read_partitions_to_verify<'a, 'b>(
    ops: &mut impl GblOps<'a, 'b>,
    partitions_to_verify: &mut ArrayMaxParts<(Partition, bool)>,
) -> IntegrationResult<usize> {
    let mut requested: [RequestedPartition; MAX_REQUESTED_PARTITIONS_TO_VERIFY] =
        Default::default();

    let partitions_num = match ops.avb_read_partitions_to_verify(&mut requested) {
        Ok(num) => num,
        // Providing custom partitions is optional for FW.
        Err(IoError::NotImplemented) => 0,
        Err(e) => return Err(e.into()),
    };

    for partition in requested.iter().take(partitions_num) {
        partitions_to_verify
            .try_push((
                Partition::PlatformSpecific(RawName::new(partition.name_cstr()?)?),
                partition.required,
            ))
            .map_err(|_| Error::TooManyPartitions(MAX_PARTITIONS_TO_VERIFY))?;
    }

    Ok(partitions_num)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_requested_partition_default_is_empty() {
        assert_eq!(RequestedPartition::default().name_cstr(), Ok(c""));
    }

    #[test]
    fn test_requested_partition_exposed_buffer_len() {
        assert_eq!(
            RequestedPartition::default().name_buffer_mut().len(),
            PARTITION_NAME_MAX_SIZE - 3
        );
    }

    #[test]
    fn test_requested_partition_form_partition_name() {
        let mut partition = RequestedPartition::default();
        let partition_name = b"boot";

        let slice = partition.name_buffer_mut();
        slice[..partition_name.len()].copy_from_slice(partition_name);
        // Null terminate.
        slice[partition_name.len()] = 0;

        assert_eq!(partition.name_cstr(), Ok(c"boot"));
    }
}
