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

//! Android virtualization framework support for GBL

use core::ffi::CStr;
use core::fmt::{Display, Formatter, Result as FmtResult, Write};

use arrayvec::ArrayString;
use liberror::Error;
use static_assertions::const_assert;

use crate::partition::RAW_PARTITION_NAME_LEN;
use crate::slots::Slot;
use crate::{GblOps, Result};

fn slot_num(slot: &Slot) -> Result<u8> {
    if slot.suffix.0.is_ascii_lowercase() {
        Ok(slot.suffix.0 as u8 - 'a' as u8)
    } else {
        Err(Error::OutOfRange.into())
    }
}

type PartitionNameArray = ArrayString<{ RAW_PARTITION_NAME_LEN + 1 }>; // for the nul-byte

/// pVM firmware partition descriptor
pub struct PvmfwPartitionDesc {
    name: PartitionNameArray,
    /// Partition slot number
    pub slot: u8,
    /// Partition size
    pub size: usize,
}

impl PvmfwPartitionDesc {
    fn new(mut name: PartitionNameArray, slot: u8, size: usize) -> Self {
        if name.as_bytes().last() != Some(&0u8) {
            name.push('\0'); // Nul-terminate so we can construct a CStr later
        }
        Self { name, slot, size }
    }

    #[allow(dead_code)] // TODO use this method to get partition name for verification
    /// Return partition name as &CStr
    pub fn name_as_cstr(&self) -> &CStr {
        CStr::from_bytes_with_nul(&self.name.as_bytes()).unwrap()
    }

    /// Return partition name as &str
    pub fn name_as_str(&self) -> &str {
        &self.name.as_str()[..self.name.len() - 1]
    }
}

impl Display for PvmfwPartitionDesc {
    fn fmt(&self, f: &mut Formatter) -> FmtResult {
        write!(f, "pVM fw partition: '{}' (slot {}, size {:#0x?})", self.name, self.slot, self.size)
    }
}

/// Determine active pvmfw partition, and return a descriptor
pub fn find_pvmfw_partition<'a, 'b>(ops: &mut impl GblOps<'a, 'b>) -> Result<PvmfwPartitionDesc> {
    const DEFAULT_PVMFW_PARTITION: &str = "pvmfw";
    const_assert!(DEFAULT_PVMFW_PARTITION.len() < RAW_PARTITION_NAME_LEN - 2); // two bytes for suffix

    let mut partition_name = PartitionNameArray::from(DEFAULT_PVMFW_PARTITION).unwrap();

    if let Ok(slot) = ops.get_current_slot() {
        write!(partition_name, "_{}", slot.suffix.0).map_err(|_| Error::BadBufferSize)?;
        if let Some(sz) = ops.partition_size(&partition_name)? {
            return Ok(PvmfwPartitionDesc::new(partition_name, slot_num(&slot)?, sz as usize));
        }
        partition_name.truncate(DEFAULT_PVMFW_PARTITION.len());
    }

    if let Some(sz) = ops.partition_size(&partition_name)? {
        return Ok(PvmfwPartitionDesc::new(partition_name, 0, sz as usize));
    }

    // Fallback to _a slot
    partition_name.try_push_str("_a").map_err(|_| Error::BadBufferSize)?;
    if let Some(sz) = ops.partition_size(&partition_name)? {
        return Ok(PvmfwPartitionDesc::new(partition_name, 0, sz as usize));
    }
    Err(Error::NotFound.into())
}

#[cfg(test)]
mod test {
    use crate::ops::test::{FakeGblOps, FakeGblOpsStorage};

    use super::*;

    const PART_SIZE: usize = 4096;

    fn make_pvmfw_storage(part_name: &CStr) -> FakeGblOpsStorage {
        let mut storage = FakeGblOpsStorage::default();
        storage.add_raw_device(part_name, [0u8; PART_SIZE]);
        storage
    }

    #[test]
    fn test_find_pvmfw_partition() {
        let part =
            find_pvmfw_partition(&mut FakeGblOps::new(&make_pvmfw_storage(c"pvmfw_a"))).unwrap();
        assert_eq!(part.name_as_str(), "pvmfw_a");
        assert_eq!(part.size, PART_SIZE);
        assert_eq!(part.slot, 0u8);

        let part =
            find_pvmfw_partition(&mut FakeGblOps::new(&make_pvmfw_storage(c"pvmfw"))).unwrap();
        assert_eq!(part.name_as_str(), "pvmfw");
        assert_eq!(part.size, PART_SIZE);
        assert_eq!(part.slot, 0u8);

        assert!(
            find_pvmfw_partition(&mut FakeGblOps::new(&make_pvmfw_storage(c"pvmfw_b"))).is_err()
        );
    }
}
