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
use core::fmt::Write;

use arrayvec::ArrayString;
use liberror::Error;
use static_assertions::const_assert;

use crate::partition::RAW_PARTITION_NAME_LEN;
use crate::{GblOps, Result};

pub const DEFAULT_PVMFW_PART_NAME_CSTR: &CStr = c"pvmfw";
pub const DEFAULT_PVMFW_PART_NAME: &str = "pvmfw";
const_assert!(DEFAULT_PVMFW_PART_NAME.len() < RAW_PARTITION_NAME_LEN - 2); // two bytes for suffix

type PartitionNameArray = ArrayString<{ RAW_PARTITION_NAME_LEN }>;

/// Find the name of the pvmfw partition in the system
pub fn find_pvmfw_partition<'a, 'b>(ops: &mut impl GblOps<'a, 'b>) -> Result<PartitionNameArray> {
    let mut partition_name = PartitionNameArray::from(DEFAULT_PVMFW_PART_NAME).unwrap();

    if let Ok(slot) = ops.get_current_slot() {
        write!(partition_name, "_{}", slot.suffix.0).map_err(|_| Error::BadBufferSize)?;
        if ops.partition_size(&partition_name)?.is_some() {
            return Ok(partition_name);
        }
        partition_name.truncate(DEFAULT_PVMFW_PART_NAME.len());
    }
    if ops.partition_size(&partition_name)?.is_some() {
        return Ok(partition_name);
    }
    // Fallback to _a slot
    partition_name.try_push_str("_a").map_err(|_| Error::BadBufferSize)?;
    Ok(partition_name)
}

#[cfg(test)]
mod test {
    use crate::ops::test::{slot, FakeGblOps, FakeGblOpsStorage};

    use super::*;

    const PART_SIZE: usize = 4096;

    fn make_pvmfw_storage(part_name: &CStr) -> FakeGblOpsStorage {
        let mut storage = FakeGblOpsStorage::default();
        storage.add_raw_device(part_name, [0u8; PART_SIZE]);
        storage
    }

    fn make_test_ops(suffix: char, storage: &FakeGblOpsStorage) -> FakeGblOps {
        let mut ops = FakeGblOps::new(&storage);
        ops.current_slot = Some(Ok(slot(suffix)));
        ops
    }

    #[test]
    fn test_find_pvmfw_partition() {
        let storage = make_pvmfw_storage(c"pvmfw_a");
        let mut ops = make_test_ops('a', &storage);
        let name = find_pvmfw_partition(&mut ops).unwrap();
        assert_eq!(name.as_str(), "pvmfw_a");

        let storage = make_pvmfw_storage(c"pvmfw");
        let mut ops = make_test_ops('a', &storage);
        let name = find_pvmfw_partition(&mut ops).unwrap();
        assert_eq!(name.as_str(), "pvmfw");

        let storage = make_pvmfw_storage(c"pvmfw_b");
        let mut ops = make_test_ops('a', &storage);
        let name = find_pvmfw_partition(&mut ops).unwrap();
        assert_eq!(name.as_str(), "pvmfw_a");
    }
}
