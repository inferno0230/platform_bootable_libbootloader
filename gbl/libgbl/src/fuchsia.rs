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

#![cfg_attr(not(test), no_std)]
pub mod slots;
extern crate crc32fast;
extern crate zerocopy;

pub use slots::*;
use zerocopy::byteorder::network_endian::U32 as NetworkEndianU32;
use zerocopy::{AsBytes, ByteSlice, FromBytes, FromZeroes, Ref};

/// Custom error type
#[derive(PartialEq, Eq, Debug)]
pub enum AbrSlotError {
    BadMagic,
    BadVersion,
    BadCrc,
    BadIndex,
    BufferTooSmall,
}

#[derive(PartialEq, Eq, Debug)]
pub enum CacheStatus {
    Clean,
    Dirty,
}

pub const DEFAULT_PRIORITY: u8 = 15;
pub const DEFAULT_RETRIES: u8 = 7;

#[repr(C, packed)]
#[derive(AsBytes, FromBytes, FromZeroes, PartialEq, Eq, Copy, Clone, Debug)]
pub(crate) struct AbrSlotData {
    pub priority: u8,
    pub tries: u8,
    pub successful: u8,
    pub unbootable_reason: u8,
}

impl Default for AbrSlotData {
    fn default() -> Self {
        Self {
            priority: DEFAULT_PRIORITY,
            tries: DEFAULT_RETRIES,
            successful: 0,
            unbootable_reason: 0,
        }
    }
}

const ONESHOT_FLAG_NONE: u8 = 0;
const ONESHOT_FLAG_RECOVERY: u8 = 1 << 0;
const ONESHOT_FLAG_BOOTLOADER: u8 = 1 << 1;
const ONESHOT_FLAG_SLOT: u8 = 1 << 2;
const ONESHOT_SLOT_IDX_OFFSET: usize = 4;
const ONESHOT_SLOT_IDX_MASK: u8 = 0xF;

const ABR_MAGIC: [u8; 4] = [b'\0', b'A', b'B', b'0'];
const ABR_VERSION_MAJOR: u8 = 2;
const ABR_VERSION_MINOR: u8 = 3;

#[repr(C, packed)]
#[derive(AsBytes, FromBytes, FromZeroes, PartialEq, Eq, Copy, Clone, Debug)]
pub(crate) struct AbrData {
    pub magic: [u8; 4],
    pub version_major: u8,
    pub version_minor: u8,
    pub reserved: [u8; 2],
    pub slot_data: [AbrSlotData; 2],
    pub oneshot_flag: u8,
    pub reserved2: [u8; 11],
    pub crc32: NetworkEndianU32,
}

impl AbrData {
    fn calculate_crc32(&self) -> u32 {
        use core::mem::size_of_val;
        use crc32fast::Hasher;

        let mut hasher = Hasher::new();
        // The AbrData struct is packed, which means that multi-byte fields
        // may not be properly aligned.
        // Taking a reference to an unaligned field is not permitted,
        // so we cheat and copy the value to a properly aligned variable,
        // then use that in the size calculation.
        let crc32 = self.crc32.get();
        hasher.update(&self.as_bytes()[..(size_of_val(self) - size_of_val(&crc32))]);
        hasher.finalize()
    }
}

impl Default for AbrData {
    fn default() -> Self {
        let mut data = Self {
            magic: ABR_MAGIC,
            version_major: ABR_VERSION_MAJOR,
            version_minor: ABR_VERSION_MINOR,
            reserved: Default::default(),
            slot_data: Default::default(),
            oneshot_flag: 0,
            reserved2: Default::default(),
            crc32: NetworkEndianU32::ZERO,
        };
        data.crc32.set(data.calculate_crc32());
        data
    }
}

#[derive(PartialEq, Eq, Debug)]
pub(crate) struct SlotBlock {
    cache_status: CacheStatus,
    abr_data: AbrData,
}

impl SlotBlock {
    pub fn get_mut_data(&mut self) -> &mut AbrData {
        self.cache_status = CacheStatus::Dirty;
        &mut self.abr_data
    }

    pub fn get_data(&self) -> &AbrData {
        &self.abr_data
    }

    pub fn deserialize<B: ByteSlice>(buffer: B) -> Result<Self, AbrSlotError> {
        let abr_data = Ref::<B, AbrData>::new_from_prefix(buffer)
            .ok_or(AbrSlotError::BufferTooSmall)?
            .0;

        if abr_data.magic != ABR_MAGIC {
            return Err(AbrSlotError::BadMagic);
        }
        if abr_data.version_major > ABR_VERSION_MAJOR {
            return Err(AbrSlotError::BadVersion);
        }

        if abr_data.crc32.get() != abr_data.calculate_crc32() {
            return Err(AbrSlotError::BadCrc);
        }

        let block = SlotBlock {
            cache_status: CacheStatus::Clean,
            abr_data: *abr_data,
        };

        Ok(block)
    }
}

impl Default for SlotBlock {
    fn default() -> Self {
        Self {
            cache_status: CacheStatus::Clean,
            abr_data: Default::default(),
        }
    }
}

use core::convert::{TryFrom, TryInto};

impl private::SlotGet for SlotBlock {
    fn get_slot_by_number(&self, number: usize) -> Result<Slot, Error> {
        let abr_slot = self.abr_data.slot_data.get(number).ok_or(Error::Other)?;

        let suffix = Suffix::from(
            char::try_from(u32::try_from(number).map_err(|_| Error::Other)? + u32::from('a'))
                .map_err(|_| Error::Other)?,
        );

        let bootability = match (abr_slot.successful, abr_slot.tries) {
            (s, _) if s != 0 => Bootability::Successful,
            (0, t) if t > 0 => Bootability::Retriable(t.into()),
            (_, _) => Bootability::Unbootable(abr_slot.unbootable_reason.into()),
        };

        Ok(Slot {
            suffix,
            priority: abr_slot.priority.into(),
            bootability,
        })
    }
}

impl Manager for SlotBlock {
    fn get_boot_target(&self) -> BootTarget {
        self.slots_iter()
            .filter(|slot| slot.is_bootable())
            .max_by_key(|slot| slot.priority)
            .map_or(BootTarget::Recovery(None), BootTarget::NormalBoot)
    }

    fn get_slot_last_set_active(&self) -> Slot {
        // We can safely assume that we have at least one slot.
        self.slots_iter().max_by_key(|slot| slot.priority).unwrap()
    }

    fn slots_iter(&self) -> SlotIterator {
        SlotIterator::new(self)
    }

    fn set_slot_unbootable(
        &mut self,
        slot_suffix: Suffix,
        reason: UnbootableReason,
    ) -> Result<(), Error> {
        let (idx, slot) = self.get_index_and_slot_with_suffix(slot_suffix)?;
        if slot.bootability == Bootability::Unbootable(reason) {
            return Ok(());
        }

        let abr_data = self.get_mut_data();
        let slot_data = &mut abr_data.slot_data[idx];
        slot_data.unbootable_reason = reason.into();
        slot_data.tries = 0;
        slot_data.successful = 0;

        Ok(())
    }

    fn mark_slot_tried(&mut self, slot_suffix: Suffix) -> Result<(), Error> {
        let (idx, slot) = self.get_index_and_slot_with_suffix(slot_suffix)?;

        match slot.bootability {
            Bootability::Unbootable(_) => Err(Error::PermissionDenied),
            Bootability::Retriable(_) => {
                let abr_slot = &mut self.get_mut_data().slot_data[idx];
                abr_slot.tries -= 1;
                if abr_slot.tries == 0 {
                    abr_slot.unbootable_reason = UnbootableReason::NoMoreTries.into();
                }
                Ok(())
            }
            Bootability::Successful => Ok(()),
        }
    }

    fn set_active_slot(&mut self, slot_suffix: Suffix) -> Result<(), Error> {
        let (idx, _) = self.get_index_and_slot_with_suffix(slot_suffix)?;

        let abr_data = &mut self.get_mut_data();
        for (i, slot) in abr_data.slot_data.iter_mut().enumerate() {
            if i == idx {
                *slot = Default::default();
            } else {
                slot.priority = DEFAULT_PRIORITY - 1;
            }
        }
        Ok(())
    }

    fn get_oneshot_status(&self) -> Option<OneShot> {
        match self.abr_data.oneshot_flag {
            ONESHOT_FLAG_NONE => None,
            ONESHOT_FLAG_RECOVERY => Some(OneShot::Continue(BootTarget::Recovery(None))),
            ONESHOT_FLAG_BOOTLOADER => Some(OneShot::Bootloader),
            val if val & ONESHOT_FLAG_SLOT != 0 => {
                let maybe_idx = (val >> ONESHOT_SLOT_IDX_OFFSET) & ONESHOT_SLOT_IDX_MASK;
                self.slots_iter()
                    .nth(maybe_idx.into())
                    .map(|slot| OneShot::Continue(BootTarget::NormalBoot(slot)))
            }
            _ => None,
        }
    }

    fn set_oneshot_status(&mut self, oneshot: OneShot) -> Result<(), Error> {
        // TODO(dovs): gate behind avb unlock status

        if Some(oneshot) == self.get_oneshot_status() {
            return Ok(());
        }

        self.get_mut_data().oneshot_flag = match oneshot {
            OneShot::Bootloader => ONESHOT_FLAG_BOOTLOADER,
            OneShot::Continue(BootTarget::Recovery(None)) => ONESHOT_FLAG_RECOVERY,
            OneShot::Continue(BootTarget::Recovery(Some(_))) => Err(Error::PermissionDenied)?,
            OneShot::Continue(BootTarget::NormalBoot(s)) => {
                let (idx, _) = self
                    .slots_iter()
                    .enumerate()
                    .find(|(_, slot)| slot.suffix == s.suffix)
                    .ok_or(Error::NoSuchSlot(s.suffix))?;
                slot_index_to_oneshot_flag(idx).map_err(|_| Error::NoSuchSlot(s.suffix))?
            }
        };

        Ok(())
    }

    fn clear_oneshot_status(&mut self) {
        if self.get_oneshot_status().is_some() {
            self.get_mut_data().oneshot_flag = ONESHOT_FLAG_NONE;
        }
    }

    fn write_back(&mut self) {
        if self.cache_status == CacheStatus::Clean {
            return;
        }

        let data = self.get_mut_data();
        data.version_minor = ABR_VERSION_MINOR;
        data.crc32 = data.calculate_crc32().into();
    }
}

fn slot_index_to_oneshot_flag(idx: usize) -> Result<u8, AbrSlotError> {
    if idx > ONESHOT_SLOT_IDX_MASK.into() {
        return Err(AbrSlotError::BadIndex);
    }

    let bits: u8 = idx.try_into().or(Err(AbrSlotError::BadIndex))?;
    Ok((bits << ONESHOT_SLOT_IDX_OFFSET) | ONESHOT_FLAG_SLOT)
}

impl SlotBlock {
    fn get_index_and_slot_with_suffix(&self, slot_suffix: Suffix) -> Result<(usize, Slot), Error> {
        self.slots_iter()
            .enumerate()
            .find(|(_, s)| s.suffix == slot_suffix)
            .ok_or(Error::NoSuchSlot(slot_suffix))
    }
}
