// Copyright (C) 2024  Google LLC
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

use super::partition::{MetadataBytes, MetadataParseError, SlotBlock};
use super::{
    BootTarget, BootToken, Bootability, Error, Manager, OneShot, RecoveryTarget, Slot,
    SlotIterator, Suffix, UnbootableReason,
};

use core::convert::TryInto;
use core::iter::zip;
use core::mem::size_of;
use core::ops::{BitAnd, BitOr, Not, Shl, Shr};
use crc32fast::Hasher;
use zerocopy::byteorder::little_endian::U32 as LittleEndianU32;
use zerocopy::{AsBytes, FromBytes, FromZeroes};

extern crate static_assertions;

const MAX_SLOTS: u8 = 4;

// TODO(b/332338968): remove the manual field definitions and use bindgen definitions.

// Helper function to extract values from bitfields.
// Preconditions:
// 1) All bits in a bitfield are consecutive.
// 1a) No fields interleave their bits.
// 2) `offset` defines the position of the least significant bit in the field.
// 3) If a bit is set in `mask`, all bits of lower significance are set.
// 4) If a bit is NOT set in `mask`, all bits of greater significance are NOT set.
fn get_field<N, R>(base: N, offset: N, mask: N) -> R
where
    N: Shr<Output = N> + BitAnd<Output = N>,
    R: Default + TryFrom<N>,
{
    ((base >> offset) & mask).try_into().unwrap_or_default()
}

// Helper function to set values in bit fields.
// All the preconditions for `get_field` apply.
// Returns the modified field. It is the caller's responsibility
// to assign the result appropriately.
fn set_field<N, R>(base: N, val: R, offset: N, mask: N) -> N
where
    N: Copy + Shl<Output = N> + BitAnd<Output = N> + BitOr<Output = N> + Not<Output = N>,
    R: Into<N>,
{
    (base & !(mask << offset)) | ((val.into() & mask) << offset)
}

const DEFAULT_PRIORITY: u8 = 7;
const DEFAULT_RETRIES: u8 = 7;

/// Android reference implementation for slot-specific metadata.
/// See `BootloaderControl` for more background information.
///
/// Does NOT contain unbootable reason information.
// TODO(b/332338968): get definition from bindgen
#[repr(C, packed)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, AsBytes, FromBytes, FromZeroes)]
struct SlotMetaData(u16);

impl SlotMetaData {
    const PRIORITY_MASK: u16 = 0b1111;
    const PRIORITY_OFFSET: u16 = 0;

    const TRIES_MASK: u16 = 0b111;
    const TRIES_OFFSET: u16 = 4;

    const SUCCESSFUL_MASK: u16 = 0b1;
    const SUCCESSFUL_OFFSET: u16 = 7;

    const VERITY_CORRUPTED_MASK: u16 = 0b1;
    const VERITY_CORRUPTED_OFFSET: u16 = 8;

    fn priority(&self) -> u8 {
        get_field(self.0, Self::PRIORITY_OFFSET, Self::PRIORITY_MASK)
    }
    fn set_priority(&mut self, priority: u8) {
        self.0 = set_field(self.0, priority, Self::PRIORITY_OFFSET, Self::PRIORITY_MASK)
    }

    fn tries(&self) -> u8 {
        get_field(self.0, Self::TRIES_OFFSET, Self::TRIES_MASK)
    }
    fn set_tries(&mut self, tries: u8) {
        self.0 = set_field(self.0, tries, Self::TRIES_OFFSET, Self::TRIES_MASK)
    }

    fn successful(&self) -> bool {
        get_field::<_, u8>(self.0, Self::SUCCESSFUL_OFFSET, Self::SUCCESSFUL_MASK) != 0
    }
    fn set_successful(&mut self, successful: bool) {
        self.0 = set_field(self.0, successful, Self::SUCCESSFUL_OFFSET, Self::SUCCESSFUL_MASK);
    }

    fn verity_corrupted(&self) -> bool {
        get_field::<_, u8>(self.0, Self::VERITY_CORRUPTED_OFFSET, Self::VERITY_CORRUPTED_MASK) != 0
    }
    fn set_verity_corrupted(&mut self, verity_corrupted: bool) {
        self.0 = set_field(
            self.0,
            verity_corrupted,
            Self::VERITY_CORRUPTED_OFFSET,
            Self::VERITY_CORRUPTED_MASK,
        );
    }
}
static_assertions::const_assert_eq!(
    core::mem::size_of::<SlotMetaData>(),
    core::mem::size_of::<u16>()
);

impl Default for SlotMetaData {
    fn default() -> Self {
        let mut val = Self(0);
        val.set_priority(DEFAULT_PRIORITY);
        val.set_tries(DEFAULT_RETRIES);

        val
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, AsBytes, FromBytes, FromZeroes)]
#[repr(C, packed)]
struct ControlBits(u16);

impl ControlBits {
    const NB_SLOT_MASK: u16 = 0b111;
    const NB_SLOT_OFFSET: u16 = 0;

    const RECOVERY_TRIES_MASK: u16 = 0b111;
    const RECOVERY_TRIES_OFFSET: u16 = 3;

    const MERGE_STATUS_MASK: u16 = 0b111;
    const MERGE_STATUS_OFFSET: u16 = 6;

    fn nb_slots(&self) -> u8 {
        core::cmp::min(get_field(self.0, Self::NB_SLOT_OFFSET, Self::NB_SLOT_MASK), MAX_SLOTS)
    }
    fn set_nb_slots(&mut self, nb_slots: u8) {
        self.0 = set_field(
            self.0,
            core::cmp::min(nb_slots, MAX_SLOTS),
            Self::NB_SLOT_OFFSET,
            Self::NB_SLOT_MASK,
        );
    }

    fn recovery_tries(&self) -> u8 {
        get_field(self.0, Self::RECOVERY_TRIES_OFFSET, Self::RECOVERY_TRIES_MASK)
    }
    fn set_recovery_tries(&mut self, recovery_tries: u8) {
        self.0 = set_field(
            self.0,
            recovery_tries,
            Self::RECOVERY_TRIES_OFFSET,
            Self::RECOVERY_TRIES_MASK,
        );
    }

    fn merge_status(&self) -> u8 {
        get_field(self.0, Self::MERGE_STATUS_OFFSET, Self::MERGE_STATUS_MASK)
    }
    fn set_merge_status(&mut self, merge_status: u8) {
        self.0 =
            set_field(self.0, merge_status, Self::MERGE_STATUS_OFFSET, Self::MERGE_STATUS_MASK);
    }
}

const BOOT_CTRL_MAGIC: u32 = 0x42414342;
const BOOT_CTRL_VERSION: u8 = 1;

/// The reference implementation for Android A/B bootloader message structures.
/// It is designed to be put in the `slot_suffix` field of the `bootloader_message`
/// structure described bootloader_message.h.
///
/// See //hardware/interfaces/boot/1.1/default/boot_control/libboot_control.cpp
/// and //hardware/interfaces/boot/1.1/default/boot_control/include/private/boot_control_definition.h
/// for structure definition and semantics.
// TODO(b/332338968): definition comes from bindgen
#[repr(C, packed)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, AsBytes, FromBytes, FromZeroes)]
struct BootloaderControl {
    slot_suffix: [u8; 4],
    magic: u32,
    version: u8,
    control_bits: ControlBits,
    reserved0: [u8; 1],
    slot_metadata: [SlotMetaData; MAX_SLOTS as usize],
    reserved1: [u8; 8],
    crc32: LittleEndianU32,
}
static_assertions::const_assert_eq!(core::mem::size_of::<BootloaderControl>(), 32);

impl BootloaderControl {
    fn calculate_crc32(&self) -> u32 {
        let mut hasher = Hasher::new();
        hasher.update(&self.as_bytes()[..(size_of::<Self>() - size_of::<LittleEndianU32>())]);
        hasher.finalize()
    }
}

impl Default for BootloaderControl {
    fn default() -> Self {
        let mut data = Self {
            slot_suffix: Default::default(),
            magic: BOOT_CTRL_MAGIC,
            version: BOOT_CTRL_VERSION,
            control_bits: Default::default(),
            reserved0: Default::default(),
            slot_metadata: Default::default(),
            reserved1: Default::default(),
            crc32: LittleEndianU32::ZERO,
        };
        // The slot suffix field stores the current active slot,
        // which starts as the first one.
        // Notice that it stores the entire suffix,
        // including the leading underscore.
        '_'.encode_utf8(&mut data.slot_suffix[0..]);
        'a'.encode_utf8(&mut data.slot_suffix[1..]);
        data.control_bits.set_nb_slots(4);
        data.crc32.set(data.calculate_crc32());
        data
    }
}

// TODO(b/332338968): get definition of BootloaderMessage from bindgen
#[repr(C, packed)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, AsBytes, FromBytes, FromZeroes)]
struct BootloaderMessage {
    command: [u8; 32],
    // The remaining fields of this struct are not important for our uses.
}

#[repr(C, packed)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, AsBytes, FromBytes, FromZeroes)]
struct BootloaderMessageAb {
    message: BootloaderMessage,
    boot_control: BootloaderControl,
}

impl BootloaderMessageAb {
    const BOOT_MESSAGE_PARTITION_OFFSET: u64 = 0;
    const BOOT_CONTROL_PARTITION_OFFSET: u64 = 2048;

    const BOOTONCE_BOOTLOADER: &'static str = "bootonce-bootloader";
    const BOOT_RECOVERY: &'static str = "boot-recovery";
    // TODO(b/339080103): possibly add a "bootonce-recovery" constant;
}

impl MetadataBytes for BootloaderMessageAb {
    fn validate(&self) -> Result<(), MetadataParseError> {
        let boot_control = self.boot_control;
        if boot_control.magic != BOOT_CTRL_MAGIC {
            return Err(MetadataParseError::BadMagic);
        }
        if boot_control.version > BOOT_CTRL_VERSION {
            return Err(MetadataParseError::BadVersion);
        }
        if boot_control.crc32.get() != boot_control.calculate_crc32() {
            return Err(MetadataParseError::BadChecksum);
        }

        Ok(())
    }

    fn prepare_for_sync(&mut self) {
        self.boot_control.crc32 = self.boot_control.calculate_crc32().into();
    }

    fn read_from_disk<BlockDev: gbl_storage::AsBlockDevice>(
        &mut self,
        partition: &str,
        block_dev: &mut BlockDev,
    ) -> Result<(), gbl_storage::StorageError> {
        // Note: the only field in bootloader message that we care about
        // is the command. Even if the bindgen definition adds additional fields,
        // none of those matter for A/B metadata.
        block_dev.read_gpt_partition(
            partition,
            Self::BOOT_MESSAGE_PARTITION_OFFSET,
            self.message.command.as_bytes_mut(),
        )?;
        block_dev.read_gpt_partition(
            partition,
            Self::BOOT_CONTROL_PARTITION_OFFSET,
            self.boot_control.as_bytes_mut(),
        )
    }

    fn write_to_disk<BlockDev: gbl_storage::AsBlockDevice>(
        &mut self,
        partition: &str,
        block_dev: &mut BlockDev,
    ) -> Result<(), gbl_storage::StorageError> {
        // Note: the only field in bootloader message that we care about
        // is the command. Even if the bindgen definition adds additional fields,
        // none of those matter for A/B metadata.
        block_dev.write_gpt_partition_mut(
            partition,
            Self::BOOT_MESSAGE_PARTITION_OFFSET,
            self.message.command.as_bytes_mut(),
        )?;
        block_dev.write_gpt_partition_mut(
            partition,
            Self::BOOT_CONTROL_PARTITION_OFFSET,
            self.boot_control.as_bytes_mut(),
        )
    }
}

impl super::private::SlotGet for SlotBlock<'_, BootloaderMessageAb> {
    fn get_slot_by_number(&self, number: usize) -> Result<Slot, Error> {
        let lower_ascii_suffixes = ('a'..='z').map(Suffix);
        let control = &self.get_data().boot_control;
        let (suffix, &slot_data) = zip(lower_ascii_suffixes, control.slot_metadata.iter())
            // Note: there may be fewer slots than the maximum possible
            .take(control.control_bits.nb_slots().into())
            .nth(number)
            .ok_or_else(|| Suffix::try_from(number).map_or(Error::Other, Error::NoSuchSlot))?;

        let bootability = match (slot_data.successful(), slot_data.tries()) {
            (true, _) => Bootability::Successful,
            (false, t) if t > 0 => Bootability::Retriable(t.into()),
            (_, _) => Bootability::Unbootable(UnbootableReason::Unknown),
        };

        Ok(Slot { suffix, priority: slot_data.priority().into(), bootability })
    }
}

impl Manager for SlotBlock<'_, BootloaderMessageAb> {
    fn slots_iter(&self) -> SlotIterator {
        SlotIterator::new(self)
    }

    fn get_boot_target(&self) -> BootTarget {
        let maybe_recovery_target =
            BootTarget::Recovery(RecoveryTarget::Slotted(self.get_slot_last_set_active()));
        // Note: rust &str.eq counts trailing null terminators as characters,
        // so we need to split them off to get an idealized &str to compare against.
        let explicit_recovery = core::str::from_utf8(self.get_data().message.command.as_slice())
            .unwrap_or_default()
            .split_terminator('\0')
            .next()
            .unwrap_or_default()
            == BootloaderMessageAb::BOOT_RECOVERY;

        explicit_recovery.then_some(maybe_recovery_target).unwrap_or_else(|| {
            self.slots_iter()
                .filter(Slot::is_bootable)
                .max_by_key(|slot| (slot.priority, slot.suffix.rank()))
                .map_or(maybe_recovery_target, BootTarget::NormalBoot)
        })
    }

    fn set_slot_unbootable(
        &mut self,
        slot_suffix: Suffix,
        reason: UnbootableReason,
    ) -> Result<(), Error> {
        let (idx, slot) = self
            .slots_iter()
            .enumerate()
            .find(|(_, slot)| slot.suffix == slot_suffix)
            .ok_or(Error::NoSuchSlot(slot_suffix))?;
        if slot.bootability == Bootability::Unbootable(reason) {
            return Ok(());
        }

        let slot_data = &mut self.get_mut_data().boot_control.slot_metadata[idx];
        slot_data.set_tries(0);
        slot_data.set_successful(false);

        Ok(())
    }

    fn mark_boot_attempt(&mut self, boot_target: BootTarget) -> Result<BootToken, Error> {
        let target_slot = match boot_target {
            BootTarget::NormalBoot(slot) => slot,
            BootTarget::Recovery(RecoveryTarget::Dedicated) => Err(Error::OperationProhibited)?,
            BootTarget::Recovery(RecoveryTarget::Slotted(slot)) => {
                self.slots_iter()
                    .find(|s| s.suffix == slot.suffix)
                    .ok_or(Error::NoSuchSlot(slot.suffix))?;
                // Don't update metadata if we're booting into recovery.
                return self.take_boot_token().ok_or(Error::OperationProhibited);
            }
        };

        let (idx, slot) = self
            .slots_iter()
            .enumerate()
            .find(|(_, slot)| slot.suffix == target_slot.suffix)
            .ok_or(Error::NoSuchSlot(target_slot.suffix))?;
        match slot.bootability {
            Bootability::Unbootable(_) => Err(Error::OperationProhibited),
            Bootability::Retriable(_) => {
                let metadata = &mut self.get_mut_data().boot_control.slot_metadata[idx];
                metadata.set_tries(metadata.tries() - 1);
                let token = self.take_boot_token().ok_or(Error::OperationProhibited)?;
                Ok(token)
            }
            Bootability::Successful => {
                let token = self.take_boot_token().ok_or(Error::OperationProhibited)?;
                Ok(token)
            }
        }
    }

    fn set_active_slot(&mut self, slot_suffix: Suffix) -> Result<(), Error> {
        let idx = self
            .slots_iter()
            .position(|s| s.suffix == slot_suffix)
            .ok_or(Error::NoSuchSlot(slot_suffix))?;

        let data = &mut self.get_mut_data().boot_control;
        for (i, slot) in data.slot_metadata.iter_mut().enumerate() {
            if i == idx {
                *slot = Default::default();
            } else {
                slot.set_priority(DEFAULT_PRIORITY - 1);
            }
        }

        // Note: we know this is safe because the slot suffix is an ASCII char,
        // which is only 1 byte long in utf8.
        // The 0th element of self.data.slot_suffix is an underscore character.
        slot_suffix.0.encode_utf8(&mut self.get_mut_data().boot_control.slot_suffix[1..]);

        Ok(())
    }

    fn get_oneshot_status(&self) -> Option<OneShot> {
        // Note: rust &str.eq counts trailing null terminators as characters,
        // so we need to split them off to get an idealized &str to compare against.
        // TODO(b/339080103): it is almost certain that Android does not differentiate
        // between "regular" boot to recovery and oneshot boot to recovery.
        // See if we can cheat a way for ourselves to do that.
        match core::str::from_utf8(self.get_data().message.command.as_slice())
            .ok()?
            .split_terminator('\0')
            .next()?
        {
            BootloaderMessageAb::BOOTONCE_BOOTLOADER => Some(OneShot::Bootloader),
            BootloaderMessageAb::BOOT_RECOVERY => {
                Some(OneShot::Continue(RecoveryTarget::Slotted(self.get_slot_last_set_active())))
            }
            _ => None,
        }
    }

    fn set_oneshot_status(&mut self, oneshot: OneShot) -> Result<(), Error> {
        let cmd = match oneshot {
            OneShot::Bootloader => BootloaderMessageAb::BOOTONCE_BOOTLOADER,
            // TODO(b/339080103): this is probably wrong because Android does not have
            // the concept of a "oneshot" recovery boot.
            OneShot::Continue(RecoveryTarget::Slotted(slot)) => {
                self.set_active_slot(slot.suffix)?;
                BootloaderMessageAb::BOOT_RECOVERY
            }
            _ => Err(Error::OperationProhibited)?,
        };

        let command = &mut self.get_mut_data().message.command;
        command.zero();
        command[..cmd.len()].copy_from_slice(cmd.as_bytes());
        Ok(())
    }

    fn clear_oneshot_status(&mut self) {
        match core::str::from_utf8(self.get_data().message.command.as_slice()) {
            Ok(s) => {
                let st = s.split_terminator('\0').next();
                if st == Some(BootloaderMessageAb::BOOTONCE_BOOTLOADER)
                // TODO(b/339080103): have something more nuanced
                    || st == Some(BootloaderMessageAb::BOOT_RECOVERY)
                {
                    self.get_mut_data().message.command.zero();
                }
            }
            Err(_) => {
                self.get_mut_data().message.command.zero();
            }
        }
    }

    fn write_back<B: gbl_storage::AsBlockDevice>(&mut self, block_dev: &mut B) {
        self.sync_to_disk(block_dev)
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::slots::{
        android::BootloaderMessageAb,
        partition::{CacheStatus, MetadataBytes},
    };
    use gbl_storage_testlib::{AsBlockDevice, BackingStore, TestBlockDeviceBuilder};
    use safemath::SafeNum;

    #[test]
    fn test_slot_block_defaults() {
        let sb: SlotBlock<BootloaderMessageAb> = Default::default();
        let expected: Vec<Slot> = ('a'..='d')
            .map(|c| Slot {
                suffix: c.into(),
                priority: DEFAULT_PRIORITY.into(),
                bootability: Bootability::Retriable(sb.get_max_retries()),
            })
            .collect();
        let actual: Vec<Slot> = sb.slots_iter().collect();
        assert_eq!(actual, expected);
        assert_eq!(sb.get_oneshot_status(), None);
        assert_eq!(sb.get_boot_target(), BootTarget::NormalBoot(expected[0]));
        // Include the explicit null bytes for safety.
        assert_eq!(sb.get_data().boot_control.slot_suffix.as_slice(), "_a\0\0".as_bytes());
    }

    #[test]
    fn test_slot_block_fewer_slots() {
        let mut sb: SlotBlock<BootloaderMessageAb> = Default::default();
        sb.get_mut_data().boot_control.control_bits.set_nb_slots(2);

        let expected: Vec<Slot> = ('a'..='b')
            .map(|c| Slot {
                suffix: c.into(),
                priority: DEFAULT_PRIORITY.into(),
                bootability: Bootability::Retriable(sb.get_max_retries()),
            })
            .collect();
        let actual: Vec<Slot> = sb.slots_iter().collect();
        assert_eq!(actual, expected);
    }

    #[test]
    fn test_slot_block_slot_count_saturates() {
        let mut msg: BootloaderMessageAb = Default::default();
        msg.boot_control.control_bits.set_nb_slots(255);
        assert_eq!(msg.boot_control.control_bits.nb_slots(), MAX_SLOTS);

        let mut sb: SlotBlock<BootloaderMessageAb> = Default::default();
        sb.get_mut_data().boot_control.control_bits.set_nb_slots(255);
        assert_eq!(sb.slots_iter().count(), MAX_SLOTS.into());
    }

    #[test]
    fn test_slot_block_parse() {
        let msg: BootloaderMessageAb = Default::default();
        assert_eq!(msg.validate(), Ok(()));
    }

    #[test]
    fn test_slot_block_parse_bad_magic() {
        let mut msg: BootloaderMessageAb = Default::default();
        msg.boot_control.magic += 1;
        assert_eq!(msg.validate(), Err(MetadataParseError::BadMagic));
    }

    #[test]
    fn test_slot_block_parse_bad_version() {
        let mut msg: BootloaderMessageAb = Default::default();
        msg.boot_control.version = 15;
        assert_eq!(msg.validate(), Err(MetadataParseError::BadVersion));
    }

    #[test]
    fn test_slot_block_parse_bad_crc() {
        let mut msg: BootloaderMessageAb = Default::default();
        let bad_crc = msg.boot_control.crc32.get() ^ LittleEndianU32::MAX_VALUE.get();
        msg.boot_control.crc32 = bad_crc.into();
        assert_eq!(msg.validate(), Err(MetadataParseError::BadChecksum));
    }

    #[test]
    fn test_get_boot_target_recovery() {
        let mut sb: SlotBlock<BootloaderMessageAb> = Default::default();
        sb.get_mut_data().boot_control.slot_metadata.iter_mut().for_each(|bits| bits.set_tries(0));
        let a_slot = sb.slots_iter().next().unwrap();

        assert_eq!(sb.get_boot_target(), BootTarget::Recovery(RecoveryTarget::Slotted(a_slot)));
    }

    #[test]
    fn test_get_boot_target_recovery_command() {
        let mut sb: SlotBlock<BootloaderMessageAb> = Default::default();
        let cmd = BootloaderMessageAb::BOOT_RECOVERY;
        sb.get_mut_data().message.command[..cmd.len()].copy_from_slice(cmd.as_bytes());

        let a_slot = sb.slots_iter().next().unwrap();
        assert_eq!(sb.get_boot_target(), BootTarget::Recovery(RecoveryTarget::Slotted(a_slot)));
    }

    #[test]
    fn test_get_boot_target_recovery_nondefault_recovery_slot() {
        let mut sb: SlotBlock<BootloaderMessageAb> = Default::default();
        let b_suffix: Suffix = 'b'.into();
        assert!(sb.set_active_slot(b_suffix).is_ok());
        sb.get_mut_data().boot_control.slot_metadata.iter_mut().for_each(|bits| bits.set_tries(0));
        let b_slot = sb.slots_iter().find(|s| s.suffix == b_suffix).unwrap();

        assert_eq!(sb.get_boot_target(), BootTarget::Recovery(RecoveryTarget::Slotted(b_slot)));
    }

    #[test]
    fn test_get_slot_last_set_active() {
        let mut sb: SlotBlock<BootloaderMessageAb> = Default::default();
        let v: Vec<Slot> = sb.slots_iter().collect();
        assert_eq!(sb.set_active_slot(v[1].suffix), Ok(()));
        assert_eq!(sb.get_slot_last_set_active(), v[1]);
        for slot in v.iter() {
            assert_eq!(sb.set_slot_unbootable(slot.suffix, UnbootableReason::NoMoreTries), Ok(()));
        }

        assert_eq!(sb.get_slot_last_set_active(), sb.slots_iter().nth(1).unwrap());
        assert_eq!(sb.get_data().boot_control.slot_suffix.as_slice(), "_b\0\0".as_bytes());
    }

    #[test]
    fn test_slot_mark_boot_attempt() {
        let mut sb: SlotBlock<BootloaderMessageAb> = Default::default();
        let slot = Slot { suffix: 'a'.into(), ..Default::default() };
        assert_eq!(sb.mark_boot_attempt(BootTarget::NormalBoot(slot)), Ok(BootToken(())));
        assert_eq!(
            sb.slots_iter().next().unwrap(),
            Slot {
                suffix: slot.suffix,
                priority: DEFAULT_PRIORITY.into(),
                bootability: Bootability::Retriable((DEFAULT_RETRIES - 1).into())
            }
        );

        // Make sure we can call exactly once
        assert_eq!(
            sb.mark_boot_attempt(BootTarget::NormalBoot(slot)),
            Err(Error::OperationProhibited)
        );
    }

    #[test]
    fn test_slot_mark_boot_attempt_no_more_tries() {
        let mut sb: SlotBlock<BootloaderMessageAb> = Default::default();
        sb.get_mut_data().boot_control.slot_metadata[0].set_tries(1);
        let slot = Slot { suffix: 'a'.into(), ..Default::default() };
        assert_eq!(sb.mark_boot_attempt(BootTarget::NormalBoot(slot)), Ok(BootToken(())));
        assert_eq!(
            sb.slots_iter().next().unwrap(),
            Slot {
                suffix: slot.suffix,
                priority: DEFAULT_PRIORITY.into(),
                // Default implementation does not track unbootable reasons
                bootability: Bootability::Unbootable(UnbootableReason::Unknown)
            }
        );
        assert_eq!(sb.get_data().boot_control.slot_metadata[0].tries(), 0);
    }

    #[test]
    fn test_slot_mark_boot_attempt_successful() {
        let mut sb: SlotBlock<BootloaderMessageAb> = Default::default();
        let initial_tries;
        {
            let metadata = &mut sb.get_mut_data().boot_control.slot_metadata[0];
            initial_tries = metadata.tries();
            metadata.set_successful(true);
        }
        let target = BootTarget::NormalBoot(Slot {
            suffix: 'a'.into(),
            priority: DEFAULT_PRIORITY.into(),
            bootability: Bootability::Successful,
        });
        assert_eq!(sb.mark_boot_attempt(target), Ok(BootToken(())));
        assert_eq!(BootTarget::NormalBoot(sb.slots_iter().next().unwrap()), target);
        assert_eq!(sb.get_data().boot_control.slot_metadata[0].tries(), initial_tries);
    }

    #[test]
    fn test_slot_mark_tried_no_such_slot() {
        let mut sb: SlotBlock<BootloaderMessageAb> = Default::default();
        let slot = Slot { suffix: '$'.into(), ..Default::default() };
        assert_eq!(
            sb.mark_boot_attempt(BootTarget::NormalBoot(slot)),
            Err(Error::NoSuchSlot(slot.suffix))
        );
    }

    #[test]
    fn test_slot_mark_tried_recovery_dedicated() {
        let mut sb: SlotBlock<BootloaderMessageAb> = Default::default();
        let recovery_tgt = BootTarget::Recovery(RecoveryTarget::Dedicated);
        assert_eq!(sb.mark_boot_attempt(recovery_tgt), Err(Error::OperationProhibited));
    }

    #[test]
    fn test_mark_slot_tried_slotted_recovery() {
        let mut sb: SlotBlock<BootloaderMessageAb> = Default::default();
        let slot = sb.slots_iter().next().unwrap();
        assert_eq!(
            sb.mark_boot_attempt(BootTarget::Recovery(RecoveryTarget::Slotted(slot))),
            Ok(BootToken(()))
        );
    }

    #[test]
    fn test_mark_slot_tried_slotted_recovery_no_such_slot() {
        let mut sb: SlotBlock<BootloaderMessageAb> = Default::default();
        let slot = Slot { suffix: '$'.into(), ..Default::default() };
        assert_eq!(
            sb.mark_boot_attempt(BootTarget::Recovery(RecoveryTarget::Slotted(slot))),
            Err(Error::NoSuchSlot(slot.suffix))
        );
    }

    #[test]
    fn test_slot_mark_tried_unbootable() {
        let mut sb: SlotBlock<BootloaderMessageAb> = Default::default();
        let slot = Slot { suffix: 'b'.into(), ..Default::default() };
        assert_eq!(sb.set_slot_unbootable(slot.suffix, UnbootableReason::UserRequested), Ok(()));
        assert_eq!(
            sb.mark_boot_attempt(BootTarget::NormalBoot(slot)),
            Err(Error::OperationProhibited)
        );
    }

    #[test]
    fn test_disk_read_and_write() {
        let part_name = "partition_moniker";
        let partition_size_bytes =
            SafeNum::from(BootloaderMessageAb::BOOT_CONTROL_PARTITION_OFFSET)
                + std::mem::size_of::<BootloaderControl>();
        let mut test_disk = TestBlockDeviceBuilder::new()
            .add_partition(part_name, BackingStore::Size(partition_size_bytes.try_into().unwrap()))
            .build();
        assert!(test_disk.sync_gpt().is_ok());

        let mut expected: SlotBlock<BootloaderMessageAb> = Default::default();
        expected.partition = part_name;
        let data = expected.get_mut_data();
        let test_str = "test_string";
        data.message.command[..test_str.len()].copy_from_slice(test_str.as_bytes());

        expected.write_back(&mut test_disk);

        let mut actual = BootloaderMessageAb::new_zeroed();
        assert!(actual.read_from_disk(part_name, &mut test_disk).is_ok());
        assert_eq!(expected.get_data(), &actual);
    }

    fn fill_str_to_buffer(s: &[u8], buffer: &mut [u8]) {
        for (b, c) in std::iter::zip(buffer.iter_mut(), s.as_bytes()) {
            *b = *c;
        }
    }

    #[test]
    fn test_oneshot() {
        let mut sb: SlotBlock<BootloaderMessageAb> = Default::default();
        let mut target_slot =
            Slot { suffix: 'b'.into(), priority: DEFAULT_PRIORITY.into(), ..Default::default() };
        assert!(sb.set_oneshot_status(OneShot::Bootloader).is_ok());
        assert_eq!(sb.get_oneshot_status(), Some(OneShot::Bootloader));

        assert!(sb
            .set_oneshot_status(OneShot::Continue(RecoveryTarget::Slotted(target_slot)))
            .is_ok());
        assert_eq!(
            sb.get_oneshot_status(),
            Some(OneShot::Continue(RecoveryTarget::Slotted(target_slot)))
        );

        target_slot.suffix = 'a'.into();
        assert!(sb
            .set_oneshot_status(OneShot::Continue(RecoveryTarget::Slotted(target_slot)))
            .is_ok());
        assert_eq!(
            sb.get_oneshot_status(),
            Some(OneShot::Continue(RecoveryTarget::Slotted(target_slot)))
        );

        sb.clear_oneshot_status();
        assert_eq!(sb.get_oneshot_status(), None);

        target_slot.suffix = '$'.into();
        assert_eq!(
            sb.set_oneshot_status(OneShot::Continue(RecoveryTarget::Slotted(target_slot))),
            Err(Error::NoSuchSlot(target_slot.suffix))
        );

        assert!(sb.set_oneshot_status(OneShot::Continue(RecoveryTarget::Dedicated)).is_err());

        fill_str_to_buffer(
            "unexpected_but_possibly_valid".as_bytes(),
            sb.get_mut_data().message.command.as_mut_slice(),
        );
        assert_eq!(sb.get_oneshot_status(), None);

        let invalid_utf8 = [128u8, 129, 130, 131, 132, 133, 134, 135];
        assert!(std::str::from_utf8(invalid_utf8.as_slice()).is_err());
        fill_str_to_buffer(
            invalid_utf8.as_slice(),
            sb.get_mut_data().message.command.as_mut_slice(),
        );
        assert_eq!(sb.get_oneshot_status(), None);
    }

    #[test]
    fn test_clear_oneshot() {
        let mut sb: SlotBlock<BootloaderMessageAb> = Default::default();
        let mut expected = sb.get_data().message.command.clone();

        fill_str_to_buffer(
            BootloaderMessageAb::BOOTONCE_BOOTLOADER.as_bytes(),
            sb.get_mut_data().message.command.as_mut_slice(),
        );

        sb.clear_oneshot_status();
        assert_eq!(expected, sb.get_data().message.command);

        let invalid_utf8 = [128u8, 129, 130, 131, 132, 133, 134, 135];
        assert!(std::str::from_utf8(invalid_utf8.as_slice()).is_err());
        fill_str_to_buffer(
            invalid_utf8.as_slice(),
            sb.get_mut_data().message.command.as_mut_slice(),
        );
        sb.clear_oneshot_status();
        assert_eq!(expected, sb.get_data().message.command);

        // Minor hack to clear the cache status on write_back
        let throwaway_partition = "throwaway_partition";
        let mut throwaway_disk = TestBlockDeviceBuilder::new()
            .add_partition(
                throwaway_partition,
                BackingStore::Size(
                    BootloaderMessageAb::BOOT_CONTROL_PARTITION_OFFSET as usize
                        + sb.get_data().as_bytes().len(),
                ),
            )
            .build();
        assert!(throwaway_disk.sync_gpt().is_ok());
        sb.partition = throwaway_partition;
        sb.write_back(&mut throwaway_disk);
        assert_eq!(sb.cache_status(), CacheStatus::Clean);

        let unknown_command = "unexpected_but_possibly_valid";
        fill_str_to_buffer(
            unknown_command.as_bytes(),
            sb.get_mut_data().message.command.as_mut_slice(),
        );
        sb.write_back(&mut throwaway_disk);
        fill_str_to_buffer(unknown_command.as_bytes(), expected.as_mut_slice());
        sb.clear_oneshot_status();
        assert_eq!(sb.cache_status(), CacheStatus::Clean);
        assert_eq!(expected, sb.get_data().message.command);
    }
}
