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
use crate::{gbl_print, gbl_println, GblOps, Result};

pub const DEFAULT_PVMFW_PART_NAME_CSTR: &CStr = c"pvmfw";
pub const DEFAULT_PVMFW_PART_NAME: &str = "pvmfw";
const_assert!(DEFAULT_PVMFW_PART_NAME.len() < RAW_PARTITION_NAME_LEN - 2); // two bytes for suffix

type PartitionNameArray = ArrayString<{ RAW_PARTITION_NAME_LEN }>;

fn find_pvmfw_partition<'a, 'b>(
    ops: &mut impl GblOps<'a, 'b>,
) -> Result<(PartitionNameArray, usize)> {
    let mut partition_name = PartitionNameArray::from(DEFAULT_PVMFW_PART_NAME).unwrap();

    if let Ok(slot) = ops.get_current_slot() {
        write!(partition_name, "_{}", slot.suffix.0).map_err(|_| Error::BadBufferSize)?;
        if let Some(sz) = ops.partition_size(&partition_name)? {
            return Ok((partition_name, sz as usize));
        }
        partition_name.truncate(DEFAULT_PVMFW_PART_NAME.len());
    }

    if let Some(sz) = ops.partition_size(&partition_name)? {
        return Ok((partition_name, sz as usize));
    }

    // Fallback to _a slot
    partition_name.try_push_str("_a").map_err(|_| Error::BadBufferSize)?;
    if let Some(sz) = ops.partition_size(&partition_name)? {
        return Ok((partition_name, sz as usize));
    }
    Err(Error::NotFound.into())
}

/// Find and load entire pvmfw partition into given slice
pub fn preload_pvmfw_partition<'a, 'b, 'c>(
    ops: &mut impl GblOps<'a, 'b>,
    load: &'c mut [u8],
) -> Result<(&'c mut [u8], &'c mut [u8])> {
    match find_pvmfw_partition(ops) {
        Ok((name, size)) => {
            gbl_println!(ops, "AVF: found partition '{}' (size {:#02x})", name.as_str(), size);
            let (pvmfw_part, load) =
                load.split_at_mut_checked(size).ok_or(Error::BufferTooSmall(Some(size)))?;
            ops.read_from_partition_sync(name.as_str(), 0, pvmfw_part)?;
            Ok((pvmfw_part, load))
        }
        Err(e) if e == Error::NotFound.into() => {
            gbl_println!(ops, "AVF: pvmfw partition not found");
            Ok((&mut [][..], load))
        }
        Err(e) => {
            gbl_println!(ops, "AVF: error loading pvmfw partition {}", e);
            Err(e)
        }
    }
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
        let (name, size) = find_pvmfw_partition(&mut ops).unwrap();
        assert_eq!(name.as_str(), "pvmfw_a");
        assert_eq!(size, PART_SIZE);

        let storage = make_pvmfw_storage(c"pvmfw");
        let mut ops = make_test_ops('a', &storage);
        let (name, size) = find_pvmfw_partition(&mut ops).unwrap();
        assert_eq!(name.as_str(), "pvmfw");
        assert_eq!(size, PART_SIZE);

        let storage = make_pvmfw_storage(c"pvmfw_b");
        let mut ops = make_test_ops('a', &storage);
        assert!(find_pvmfw_partition(&mut ops).is_err());
    }

    #[test]
    fn test_preload_pvmfw_partition() {
        let mut storage = FakeGblOpsStorage::default();
        storage.add_raw_device(c"pvmfw_a", [0xABu8; PART_SIZE]);
        let mut ops = make_test_ops('a', &storage);

        let mut buffer = [0u8; 2 * PART_SIZE];
        let (part, rest) = preload_pvmfw_partition(&mut ops, &mut buffer[..]).unwrap();
        assert!(part.iter().all(|&b| b == 0xABu8));
        assert!(part.len() == PART_SIZE);
        assert!(rest.iter().all(|&b| b == 0u8));
    }

    #[test]
    fn test_preload_pvmfw_partition_missing() {
        let storage = FakeGblOpsStorage::default();
        let mut ops = make_test_ops('a', &storage);

        let mut buffer = [0u8; 2 * PART_SIZE];
        let (part, rest) = preload_pvmfw_partition(&mut ops, &mut buffer[..]).unwrap();
        assert!(part.len() == 0);
        assert!(rest.iter().all(|&b| b == 0u8));
    }
}
