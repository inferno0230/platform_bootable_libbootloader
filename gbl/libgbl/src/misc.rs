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

//! Helpers for manipulating the bootloader_message (BCB) in the misc partition.

use crate::GblOps;
use core::{mem::MaybeUninit, slice::from_raw_parts_mut};
use liberror::Result;
use misc::BootloaderMessage;
use zerocopy::IntoBytes;

/// The partition that contains the bootloader_message (BCB).
pub(crate) const MISC_PARTITION: &str = "misc";

/// Reads the bootloader_message (BCB) from `misc` partition into an uninitialized object.
///
/// On success `bcb` would be initialized.
pub(crate) fn read_bootloader_message_to<'a, 'b, 'c>(
    ops: &mut impl GblOps<'a, 'b>,
    bcb: &'c mut MaybeUninit<BootloaderMessage>,
) -> Result<&'c mut BootloaderMessage> {
    // SAFETY: `bcb` is non-null and byte-aligned, so it must be properly aligned.
    let bcb_buf = unsafe {
        from_raw_parts_mut(
            bcb.as_mut_ptr() as *mut MaybeUninit<u8>,
            core::mem::size_of::<BootloaderMessage>(),
        )
    };
    ops.read_from_partition_sync(MISC_PARTITION, 0, bcb_buf)?;
    // SAFETY: `bcb` must be initialized by the previous operation.
    unsafe { Ok(bcb.assume_init_mut()) }
}

/// Reads the bootloader_message (BCB) from `misc` partition.
pub(crate) fn read_bootloader_message<'a, 'b>(
    ops: &mut impl GblOps<'a, 'b>,
) -> Result<BootloaderMessage> {
    let mut bcb = MaybeUninit::<BootloaderMessage>::uninit();
    read_bootloader_message_to(ops, &mut bcb)?;
    // SAFETY: `bcb` must be initialized by the previous operation.
    unsafe { Ok(bcb.assume_init()) }
}

/// Writes the bootloader_message (BCB) to `misc` partition.
pub(crate) fn write_bootloader_message<'a, 'b>(
    ops: &mut impl GblOps<'a, 'b>,
    bcb: &mut BootloaderMessage,
) -> Result<()> {
    ops.write_to_partition_sync(MISC_PARTITION, 0, bcb.as_mut_bytes())
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        constants::KiB,
        ops::test::{FakeGblOps, FakeGblOpsStorage},
    };
    use misc::AndroidBootMode;
    use zerocopy::FromZeros;

    #[test]
    fn test_read_bootloader_message_to() {
        let mut storage = FakeGblOpsStorage::default();
        storage.add_raw_device(c"misc", [0u8; KiB!(4)]);
        let mut ops = FakeGblOps::new(&storage);
        ops.write_to_partition_sync(MISC_PARTITION, 0, &mut b"bootonce-bootloader".to_vec())
            .unwrap();

        let mut bcb = MaybeUninit::<BootloaderMessage>::uninit();
        let bcb = read_bootloader_message_to(&mut ops, &mut bcb).unwrap();

        assert_eq!(bcb.boot_mode(), Ok(AndroidBootMode::BootloaderBootOnce));
    }

    #[test]
    fn test_read_bootloader_message() {
        let mut storage = FakeGblOpsStorage::default();
        storage.add_raw_device(c"misc", [0u8; KiB!(4)]);
        let mut ops = FakeGblOps::new(&storage);
        ops.write_to_partition_sync(MISC_PARTITION, 0, &mut b"bootonce-bootloader".to_vec())
            .unwrap();

        let bcb = read_bootloader_message(&mut ops).unwrap();

        assert_eq!(bcb.boot_mode(), Ok(AndroidBootMode::BootloaderBootOnce));
    }

    #[test]
    fn test_write_bootloader_message() {
        let mut storage = FakeGblOpsStorage::default();
        storage.add_raw_device(c"misc", [0u8; KiB!(4)]);
        let mut ops = FakeGblOps::new(&storage);

        let mut bcb = BootloaderMessage::new_zeroed();
        bcb.update_boot_command(AndroidBootMode::BootloaderBootOnce);
        write_bootloader_message(&mut ops, &mut bcb).unwrap();

        let bcb = read_bootloader_message(&mut ops).unwrap();
        assert_eq!(bcb.boot_mode(), Ok(AndroidBootMode::BootloaderBootOnce));
    }
}
