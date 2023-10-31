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

//! # Generic Boot Loader (gbl) Library
//!
//! TODO: documentation.

// This code is intended for use in bootloaders that typically will not support
// the Rust standard library
#![cfg_attr(not(test), no_std)]

// Adding ZBI library usage to check dependencies
extern crate zbi;

mod slots {
    // A type safe container for describing the number of retries a slot has left
    // before it becomes unbootable.
    // Slot tries can only be compared to, assigned to, or assigned from other
    // tries.
    #[derive(Copy, Clone, Debug, PartialEq, Default)]
    pub struct Tries(usize);

    impl From<usize> for Tries {
        fn from(u: usize) -> Self {
            Self(u)
        }
    }
    impl From<u8> for Tries {
        fn from(u: u8) -> Self {
            Self(u.into())
        }
    }

    // A type safe container for describing the priority of a slot.
    // Slot priorities can only be compared to, assigned to, or assigned from
    // other priorities.
    #[derive(Copy, Clone, Debug, PartialEq, Eq, Default, PartialOrd, Ord)]
    pub struct Priority(usize);

    impl From<usize> for Priority {
        fn from(u: usize) -> Self {
            Self(u)
        }
    }
    impl From<u8> for Priority {
        fn from(u: u8) -> Self {
            Self(u.into())
        }
    }

    // A type safe container for describing a slot's suffix.
    #[derive(Copy, Clone, Debug, PartialEq, Default)]
    pub struct Suffix(char);

    impl From<char> for Suffix {
        fn from(c: char) -> Self {
            Self(c)
        }
    }

    #[derive(Copy, Clone, Debug, PartialEq)]
    pub enum UnbootableReason {
        // No information is given about why this slot is not bootable.
        Unknown,
        // This slot has exhausted its retry budget and cannot be booted.
        NoMoreTries,
        // As part of a system update, the update agent downloads
        // an updated image and stores it into a slot other than the current
        // active slot. It then marks the other slots unbootable in order
        // to force the rebooting system to try to boot the updated image.
        SystemUpdate,
        // This slot has been marked unbootable by user request,
        // ususally as part of a system test.
        UserRequested,
        // This slot has failed a verification check as part of
        // Android Verified Boot.
        VerificationFailure,
    }

    impl Default for UnbootableReason {
        fn default() -> Self {
            Self::Unknown
        }
    }

    impl From<u8> for UnbootableReason {
        fn from(val: u8) -> Self {
            match val {
                0 => Self::NoMoreTries,
                1 => Self::SystemUpdate,
                2 => Self::UserRequested,
                3 => Self::VerificationFailure,
                _ => Self::Unknown,
            }
        }
    }

    impl From<UnbootableReason> for u8 {
        fn from(reason: UnbootableReason) -> Self {
            match reason {
                UnbootableReason::NoMoreTries => 0,
                UnbootableReason::SystemUpdate => 1,
                UnbootableReason::UserRequested => 2,
                UnbootableReason::VerificationFailure => 3,
                UnbootableReason::Unknown => 255,
            }
        }
    }

    #[derive(Copy, Clone, Debug, PartialEq)]
    pub enum Bootability {
        // This slot has successfully booted.
        Successful,
        // This slot cannot be booted.
        // Either it has tried to boot and failed too many times,
        // been marked unbootable explicitly as part of a system update,
        // failed a verification check,
        // been marked unbootable explicitly as part of a system test,
        // or is unbootable for some other, unknown reason.
        Unbootable(UnbootableReason),
        // This slot has not successfully booted yet but has
        // one or more attempts left before either successfully booting,
        // and being marked successful, or failing, and being marked
        // unbootable due to having no more tries.
        Retriable(Tries),
    }

    impl Default for Bootability {
        fn default() -> Self {
            Self::Unbootable(Default::default())
        }
    }

    #[derive(Copy, Clone, Debug, PartialEq, Default)]
    pub struct Slot {
        // The partition suffix for the slot.
        pub suffix: Suffix,
        // The slot's priority for booting.
        pub priority: Priority,
        // Information about a slot's boot eligibility and history.
        pub bootability: Bootability,
    }

    #[derive(Copy, Clone, Debug, PartialEq)]
    pub enum BootTarget {
        // The system will attempt a normal boot to the given slot.
        NormalBoot(Slot),
        // The system will attempt a recovery boot.
        //
        // Some platforms, such as Fuchsia, have dedicated recovery partitions with
        // special semantics. On these platforms, Recovery contains None.
        //
        // Other platforms, such as Android, do not have dedicated recovery partitions.
        // They enter recovery mode by attempting to boot a regular slot with a special
        // kernel command line and ramdisk.
        // Under these circomstances, Recovery contains the slot that will be used for recovery.
        Recovery(Option<Slot>),
    }

    impl BootTarget {
        // Get the suffix for a particular boot target.
        // Implemented for BootTarget instead of slot in order to handle
        // Fuchsia's recovery partition.
        pub fn suffix(&self) -> Suffix {
            match self {
                Self::NormalBoot(slot) | Self::Recovery(Some(slot)) => slot.suffix,
                Self::Recovery(None) => 'r'.into(),
            }
        }
    }

    pub(crate) mod private {
        use super::*;
        #[doc(hidden)]
        pub trait SlotGet {
            // Given an index, return the Slot that corresponds to that index,
            // or Error if the index is out of bounds.
            // This is intended to abstract storage details for structs that impl Manager.
            // Most implementors will use some other, internal representation for slots,
            // and will dynamically create and return Slots on the fly.
            //
            // This method is a helper, implementation detail for SlotIterator.
            // It is not intended to be called by other parts of GBL or other users.
            fn get_slot_by_number(&self, number: usize) -> Result<Slot, Error>;
        }
    }

    #[derive(Debug, PartialEq)]
    pub enum Error {
        // An API method has attempted an operation on a slot that does not exist.
        NoSuchSlot(Suffix),
        // The backend policy has denied permission for the given operation.
        PermissionDenied,
        // Unspecified error.
        Other,
    }

    // A helper structure for iterating over slots.
    pub struct SlotIterator<'a> {
        count: usize,
        slot_getter: &'a dyn Manager,
    }

    impl<'a> SlotIterator<'a> {
        pub fn new(intf: &'a dyn Manager) -> Self {
            Self { count: 0, slot_getter: intf }
        }
    }

    impl<'a> Iterator for SlotIterator<'a> {
        type Item = Slot;

        pub fn next(&mut self) -> Option<Self::Item> {
            let slot = self.slot_getter.get_slot_by_number(self.count);
            self.count += 1;
            slot.ok()
        }
    }

    #[derive(Copy, Clone, Debug, PartialEq)]
    pub enum OneShot {
        // The bootloader will stop in some kind of interactive mode.
        // This can be Fastboot, a TUI boot menu, or something similar.
        Bootloader,
        // The system will load the designated boot target and continue.
        Continue(BootTarget),
    }

    pub trait Manager: private::SlotGet {
        // Return an iterator over all regular slots on the system.
        fn slots_iter(&self) -> SlotIterator;

        // Return the current active slot,
        // or Recovery if the system will try to boot to recovery.
        fn get_boot_target(&self) -> BootTarget;

        // Return the slot last set active.
        // Note that this is different from get_boot_target in that
        // the slot last set active cannot be Recovery.
        fn get_slot_last_set_active(&self) -> Slot;

        // Given a slot suffix, update internal metadata (usually the retry count)
        // indicating that the system will have tried to boot the slot.
        //
        // Can return Err if the designated slot does not exist,
        // if it is ineligible to try,
        // or for other, backend reasons.
        fn mark_slot_tried(&mut self, slot_suffix: Suffix) -> Result<(), Error>;

        // Attempt to set the active slot.
        //
        // Can return Err if the designated slot does not exist,
        // if the bootloader does not have permission to set slots active,
        // or for other, backend policy reasons.
        fn set_active_slot(&mut self, slot_suffix: Suffix) -> Result<(), Error>;

        // Attempt to mark a slot as unbootable.
        //
        // This is used for tests to verify A/B logic
        // or by other parts of the bootloader to indicate that verification has failed.
        // Can return Err if the designated slot does not exist,
        // if the slot cannot be marked unbootable for some reason,
        // if the bootloader is locked and marking slots unbootable is not permitted,
        // or for other, backend policy reasons.
        fn set_slot_unbootable(
            &mut self,
            slot_suffix: Suffix,
            reason: UnbootableReason,
        ) -> Result<(), Error>;

        // Default for initial tries
        fn get_max_retries(&self) -> Tries {
            Tries(7)
        }

        // Optional oneshot boot support

        // Get the current oneshot boot status,
        // or None if the system will try to boot normally.
        //
        // Oneshots are a special feature for temporarily bypassing
        // normal boot flow logic.
        // This can be used as part of device flashing, for tests, or interactive development.
        fn get_oneshot_status(&self) -> Option<OneShot> {
            None
        }

        // Attempt to set the oneshot boot status.
        //
        // Returns Err if the system does not support oneshot boot,
        // if the designated slot does not exist,
        // or for other, backend reasons.
        fn set_oneshot_status(&mut self, _: Option<OneShot>) -> Result<(), Error> {
            Err(Error::PermissionDenied)
        }

        // If the slot manager caches changes before writing to a backing store,
        // write back and set the cache status to clean.
        //
        // This is useful for partition based slot setups,
        // where we do not write back every interaction in order to coalesce writes
        // and preserve disk lifetime.
        fn write_back(&mut self) -> Result<(), Error> {
            Ok(())
        }
    }

    // RAII helper object for coalescing changes.
    pub struct Cursor<'a> {
        pub ctx: &'a mut dyn Manager,
    }

    impl<'a> Drop for Cursor<'a> {
        fn drop(&mut self) {
            _ = self.ctx.write_back();
        }
    }

    mod fuchsia {
        extern crate crc32fast;
        extern crate zerocopy;

        use super::*;
        use zerocopy::{AsBytes, ByteSlice, FromBytes, FromZeroes, Ref};

        /// Custom error type
        #[derive(PartialEq, Debug)]
        pub enum AbrSlotError {
            BadMagic,
            BadVersion,
            BadCrc,
            BadIndex,
            BufferTooSmall,
            InconsistentData,
        }

        #[derive(PartialEq, Debug)]
        enum CacheStatus {
            Clean,
            Dirty,
        }

        const DEFAULT_PRIORITY: u8 = 15;
        const DEFAULT_RETRIES: u8 = 7;

        #[repr(C, packed)]
        #[derive(AsBytes, FromBytes, FromZeroes, PartialEq, Copy, Clone, Debug)]
        struct AbrSlotData {
            priority: u8,
            tries: u8,
            successful: u8,
            unbootable_reason: u8,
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
        const ABR_VERSION_MINOR: u8 = 2;

        #[repr(C, packed)]
        #[derive(AsBytes, FromBytes, FromZeroes, PartialEq, Copy, Clone, Debug)]
        struct AbrData {
            magic: [u8; 4],
            version_major: u8,
            version_minor: u8,
            reserved: [u8; 2],
            slot_data: [AbrSlotData; 2],
            oneshot_flag: u8,
            reserved2: [u8; 11],
            crc32: u32,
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
                let crc32 = self.crc32;
                hasher.update(&self.as_bytes()[..(size_of_val(self) - size_of_val(&crc32))]);
                hasher.finalize()
            }
        }

        impl Default for AbrData {
            fn default() -> Self {
                // TODO: handle endian
                let mut data = Self {
                    magic: ABR_MAGIC,
                    version_major: ABR_VERSION_MAJOR,
                    version_minor: ABR_VERSION_MINOR,
                    reserved: Default::default(),
                    slot_data: Default::default(),
                    oneshot_flag: 0,
                    reserved2: Default::default(),
                    crc32: 0,
                };
                data.crc32 = data.calculate_crc32();
                data
            }
        }

        #[derive(PartialEq, Debug)]
        struct SlotBlock {
            // TODO: need a way to write back to disk.
            cache_status: CacheStatus,
            abr_data: AbrData,
        }

        impl SlotBlock {
            pub fn deserialize<B: ByteSlice>(buffer: B) -> Result<Self, AbrSlotError> {
                // TODO: handle endian changes
                // Why though? This isn't anything that needs to leave the system.
                // Why not just permit host endian?
                let abr_data = Ref::<B, AbrData>::new_from_prefix(buffer)
                    .ok_or(AbrSlotError::BufferTooSmall)?
                    .0;

                if abr_data.magic != ABR_MAGIC {
                    return Err(AbrSlotError::BadMagic);
                }
                if abr_data.version_major != ABR_VERSION_MAJOR
                    || abr_data.version_minor != ABR_VERSION_MINOR
                {
                    return Err(AbrSlotError::BadVersion);
                }

                if abr_data
                    .slot_data
                    .iter()
                    .any(|slot| slot.successful != 0 && slot.unbootable_reason != 0)
                {
                    return Err(AbrSlotError::InconsistentData);
                }

                if abr_data.crc32 != abr_data.calculate_crc32() {
                    return Err(AbrSlotError::BadCrc);
                }

                let block = SlotBlock { cache_status: CacheStatus::Clean, abr_data: *abr_data };

                Ok(block)
            }
        }

        impl Default for SlotBlock {
            fn default() -> Self {
                Self { cache_status: CacheStatus::Clean, abr_data: Default::default() }
            }
        }

        use core::convert::{TryFrom, TryInto};

        impl private::SlotGet for SlotBlock {
            fn get_slot_by_number(&self, number: usize) -> Result<Slot, Error> {
                let abr_slot = self.abr_data.slot_data.get(number).ok_or(Error::Other)?;

                let suffix = Suffix::from(
                    char::try_from(
                        u32::try_from(number).map_err(|_| Error::Other)? + u32::from('a'),
                    )
                    .map_err(|_| Error::Other)?,
                );

                let bootability = if abr_slot.successful != 0 {
                    Bootability::Successful
                } else if abr_slot.tries != 0 {
                    Bootability::Retriable(abr_slot.tries.into())
                } else {
                    Bootability::Unbootable(abr_slot.unbootable_reason.into())
                };

                Ok(Slot { suffix, priority: abr_slot.priority.into(), bootability })
            }
        }

        impl Manager for SlotBlock {
            fn get_boot_target(&self) -> BootTarget {
                self.slots_iter()
                    .filter(|slot| !matches!(slot.bootability, Bootability::Unbootable(_)))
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
                // TODO(dovs): gate behind avb unlock status

                let (idx, slot) = self.get_index_and_slot_with_suffix(slot_suffix)?;
                if slot.bootability == Bootability::Unbootable(reason) {
                    return Ok(());
                }

                self.cache_status = CacheStatus::Dirty;
                let slot_data = &mut self.abr_data.slot_data[idx];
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
                        self.cache_status = CacheStatus::Dirty;
                        self.abr_data.slot_data[idx].tries -= 1;
                        Ok(())
                    }
                    Bootability::Successful => Ok(()),
                }
            }

            fn set_active_slot(&mut self, slot_suffix: Suffix) -> Result<(), Error> {
                // TODO(dovs): gate behind avb unlock status

                let (idx, _) = self.get_index_and_slot_with_suffix(slot_suffix)?;

                self.cache_status = CacheStatus::Dirty;
                for (i, slot) in self.abr_data.slot_data.iter_mut().enumerate() {
                    *slot = if i == idx {
                        AbrSlotData {
                            priority: DEFAULT_PRIORITY,
                            tries: DEFAULT_RETRIES,
                            successful: 0,
                            unbootable_reason: 0,
                        }
                    } else {
                        AbrSlotData {
                            priority: DEFAULT_PRIORITY - 1,
                            tries: slot.tries,
                            successful: slot.successful,
                            unbootable_reason: slot.unbootable_reason,
                        }
                    };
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

            fn set_oneshot_status(&mut self, oneshot: Option<OneShot>) -> Result<(), Error> {
                // TODO(dovs): gate behind avb unlock status

                if oneshot == self.get_oneshot_status() {
                    return Ok(());
                }

                self.abr_data.oneshot_flag = match oneshot {
                    None => ONESHOT_FLAG_NONE,
                    Some(OneShot::Bootloader) => ONESHOT_FLAG_BOOTLOADER,
                    Some(OneShot::Continue(BootTarget::Recovery(None))) => ONESHOT_FLAG_RECOVERY,
                    Some(OneShot::Continue(BootTarget::Recovery(Some(_)))) => {
                        Err(Error::PermissionDenied)?
                    }
                    Some(OneShot::Continue(BootTarget::NormalBoot(s))) => {
                        let (idx, _) = self
                            .slots_iter()
                            .enumerate()
                            .find(|(_, slot)| slot.suffix == s.suffix)
                            .ok_or(Error::NoSuchSlot(s.suffix))?;
                        slot_index_to_oneshot_flag(idx).map_err(|_| Error::NoSuchSlot(s.suffix))?
                    }
                };

                self.cache_status = CacheStatus::Dirty;
                Ok(())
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
            fn get_index_and_slot_with_suffix(
                &self,
                slot_suffix: Suffix,
            ) -> Result<(usize, Slot), Error> {
                self.slots_iter()
                    .enumerate()
                    .find(|(_, s)| s.suffix == slot_suffix)
                    .ok_or(Error::NoSuchSlot(slot_suffix))
            }
        }

        #[cfg(test)]
        mod tests {
            use super::*;

            #[test]
            fn test_slot_block_defaults() {
                let sb: SlotBlock = Default::default();
                for (slot, token) in std::iter::zip(sb.slots_iter(), ['a', 'b']) {
                    assert_eq!(
                        slot,
                        Slot {
                            suffix: token.into(),
                            priority: DEFAULT_PRIORITY.into(),
                            bootability: Bootability::Retriable(sb.get_max_retries())
                        }
                    );
                }

                assert_eq!(
                    sb.get_boot_target(),
                    BootTarget::NormalBoot(Slot {
                        suffix: 'b'.into(),
                        priority: DEFAULT_PRIORITY.into(),
                        bootability: Bootability::Retriable(sb.get_max_retries())
                    })
                );

                assert_eq!(sb.get_oneshot_status(), None);
            }

            #[test]
            fn test_suffix() {
                let slot = Slot { suffix: 'a'.into(), ..Default::default() };
                assert_eq!(BootTarget::Recovery(None).suffix(), 'r'.into());
                assert_eq!(BootTarget::Recovery(Some(slot)).suffix(), slot.suffix);
                assert_eq!(BootTarget::NormalBoot(slot).suffix(), slot.suffix);
            }

            #[test]
            fn test_slot_block_parse() {
                let sb: SlotBlock = Default::default();
                assert_eq!(SlotBlock::deserialize(sb.abr_data.as_bytes()), Ok(sb));
            }

            #[test]
            fn test_slot_block_parse_buffer_too_small() {
                let buffer: [u8; 0] = Default::default();
                assert_eq!(
                    SlotBlock::deserialize::<&[u8]>(&buffer),
                    Err(AbrSlotError::BufferTooSmall),
                );
            }

            #[test]
            fn test_slot_block_parse_bad_magic() {
                let mut sb: SlotBlock = Default::default();
                sb.abr_data.magic[0] += 1;
                assert_eq!(
                    SlotBlock::deserialize(sb.abr_data.as_bytes()),
                    Err(AbrSlotError::BadMagic)
                );
            }

            #[test]
            fn test_slot_block_parse_bad_version_major() {
                let mut sb: SlotBlock = Default::default();
                sb.abr_data.version_major = 0;
                assert_eq!(
                    SlotBlock::deserialize(sb.abr_data.as_bytes()),
                    Err(AbrSlotError::BadVersion)
                );
            }

            #[test]
            fn test_slot_block_parse_bad_version_minor() {
                let mut sb: SlotBlock = Default::default();
                sb.abr_data.version_minor = 0;
                assert_eq!(
                    SlotBlock::deserialize(sb.abr_data.as_bytes()),
                    Err(AbrSlotError::BadVersion)
                );
            }

            #[test]
            fn test_slot_block_parse_inconsistent_slot_unbootable() {
                let mut sb: SlotBlock = Default::default();
                sb.abr_data.slot_data[0].successful = 1;
                sb.abr_data.slot_data[0].unbootable_reason = UnbootableReason::SystemUpdate.into();
                assert_eq!(
                    SlotBlock::deserialize(sb.abr_data.as_bytes()),
                    Err(AbrSlotError::InconsistentData)
                );
            }

            #[test]
            fn test_slot_block_parse_bad_crc() {
                let mut sb: SlotBlock = Default::default();
                sb.abr_data.crc32 ^= sb.abr_data.crc32;
                assert_eq!(
                    SlotBlock::deserialize(sb.abr_data.as_bytes()),
                    Err(AbrSlotError::BadCrc)
                );
            }

            #[test]
            fn test_slot_mark_tried() {
                let mut sb: SlotBlock = Default::default();
                let suffix: Suffix = 'b'.into();
                for i in 1..DEFAULT_RETRIES {
                    assert_eq!(sb.mark_slot_tried(suffix), Ok(()));
                    assert_eq!(
                        sb.slots_iter().nth(1).unwrap(),
                        Slot {
                            suffix,
                            priority: DEFAULT_PRIORITY.into(),
                            bootability: Bootability::Retriable((DEFAULT_RETRIES - i).into())
                        }
                    );
                }

                assert_eq!(sb.mark_slot_tried(suffix), Ok(()));
                assert_eq!(
                    sb.slots_iter().nth(1).unwrap(),
                    Slot {
                        suffix,
                        priority: DEFAULT_PRIORITY.into(),
                        bootability: Bootability::Unbootable(UnbootableReason::NoMoreTries)
                    }
                );
            }

            #[test]
            fn test_slot_mark_tried_successful() {
                let mut sb: SlotBlock = Default::default();
                sb.abr_data.slot_data[1].successful = 1;
                let slot = Slot {
                    suffix: 'b'.into(),
                    priority: DEFAULT_PRIORITY.into(),
                    bootability: Bootability::Successful,
                };
                assert_eq!(sb.mark_slot_tried(slot.suffix), Ok(()));
                assert_eq!(sb.get_boot_target(), BootTarget::NormalBoot(slot));
            }

            #[test]
            fn test_slot_mark_tried_no_such_slot() {
                let mut sb: SlotBlock = Default::default();
                let suffix: Suffix = '$'.into();
                assert_eq!(sb.mark_slot_tried(suffix), Err(Error::NoSuchSlot(suffix)));
            }

            #[test]
            fn test_slot_mark_tried_unbootable() {
                let mut sb: SlotBlock = Default::default();
                let suffix: Suffix = 'b'.into();
                assert_eq!(sb.set_slot_unbootable(suffix, UnbootableReason::UserRequested), Ok(()));
                assert_eq!(sb.mark_slot_tried(suffix), Err(Error::PermissionDenied));
            }

            macro_rules! set_unbootable_tests {
                ($($name:ident: $value:expr,)*) => {
                    $(
                        #[test]
                        fn $name() {
                            let mut sb: SlotBlock = Default::default();
                            let suffix: Suffix = 'a'.into();
                            assert_eq!(sb.set_slot_unbootable(suffix, $value), Ok(()));
                            assert_eq!(sb.slots_iter()
                                       .find(|s| s.suffix == suffix)
                                       .unwrap()
                                       .bootability,
                                       Bootability::Unbootable($value)
                            );
                        }
                    )*
                }
            }

            use UnbootableReason::*;
            set_unbootable_tests! {
                test_set_unbootable_no_more_tries: NoMoreTries,
                test_set_unbootable_system_update: SystemUpdate,
                test_set_unbootable_user_requested: UserRequested,
                test_set_unbootable_verification_failure: VerificationFailure,
                test_set_unbootable_unknown: Unknown,
            }

            #[test]
            fn test_no_bootable_slots_boot_recovery() {
                let mut sb: SlotBlock = Default::default();
                let v: Vec<Slot> = sb.slots_iter().collect();
                for slot in v {
                    assert_eq!(
                        sb.set_slot_unbootable(slot.suffix, UnbootableReason::UserRequested),
                        Ok(())
                    );
                }
                assert_eq!(sb.get_boot_target(), BootTarget::Recovery(None));
            }

            #[test]
            fn test_set_active_slot() {
                let mut sb: SlotBlock = Default::default();
                let v: Vec<Slot> = sb.slots_iter().collect();
                // The slots are equally prioritized, so max_by_key returns the last one.
                assert_eq!(sb.get_boot_target(), BootTarget::NormalBoot(v[1]));
                assert_eq!(sb.set_active_slot(v[0].suffix), Ok(()));
                assert_eq!(sb.get_boot_target(), BootTarget::NormalBoot(v[0]));
            }

            #[test]
            fn test_set_active_slot_no_such_slot() {
                let mut sb: SlotBlock = Default::default();
                let bad_suffix: Suffix = '$'.into();
                assert_eq!(sb.set_active_slot(bad_suffix), Err(Error::NoSuchSlot(bad_suffix)));
            }

            #[test]
            fn test_get_slot_last_set_active() {
                let mut sb: SlotBlock = Default::default();
                let v: Vec<Slot> = sb.slots_iter().collect();
                assert_eq!(sb.set_active_slot(v[0].suffix), Ok(()));
                assert_eq!(sb.get_slot_last_set_active(), v[0]);
                for slot in v {
                    assert_eq!(sb.set_slot_unbootable(slot.suffix, NoMoreTries), Ok(()));
                }

                assert_eq!(sb.get_slot_last_set_active(), sb.slots_iter().next().unwrap());
            }

            macro_rules! set_oneshot_tests {
                ($($name:ident: $value:expr,)*) => {
                    $(
                        #[test]
                        fn $name(){
                            let mut sb: SlotBlock = Default::default();
                            assert_eq!(sb.set_oneshot_status($value), Ok(()));
                            assert_eq!(sb.get_oneshot_status(), $value);

                            assert_eq!(sb.get_boot_target(),
                                       BootTarget::NormalBoot(
                                           Slot{
                                               suffix: 'b'.into(),
                                               priority: DEFAULT_PRIORITY.into(),
                                               bootability: Bootability::Retriable(sb.get_max_retries()),
                                           },
                                       ));
                        }
                    )*
                }
            }

            set_oneshot_tests! {
                test_set_oneshot_clear: None,
                test_set_oneshot_bootloader: Some(OneShot::Bootloader),
                test_set_oneshot_recovery: Some(OneShot::Continue(BootTarget::Recovery(None))),
                test_set_oneshot_slot_a: Some(OneShot::Continue(BootTarget::NormalBoot(
                    Slot{
                        suffix: 'a'.into(),
                        priority: DEFAULT_PRIORITY.into(),
                        bootability: Bootability::Retriable(DEFAULT_RETRIES.into()),
                    }))),
                test_set_oneshot_slot_b: Some(OneShot::Continue(BootTarget::NormalBoot(
                    Slot{
                        suffix: 'b'.into(),
                        priority: DEFAULT_PRIORITY.into(),
                        bootability: Bootability::Retriable(DEFAULT_RETRIES.into()),
                    }))),

            }

            #[test]
            fn test_clear_oneshot_status() {
                let mut sb: SlotBlock = Default::default();
                assert_eq!(sb.set_oneshot_status(Some(OneShot::Bootloader)), Ok(()));
                assert_eq!(sb.set_oneshot_status(None), Ok(()));
                assert_eq!(sb.get_oneshot_status(), None);
            }

            #[test]
            fn test_set_oneshot_no_such_slot() {
                let mut sb: SlotBlock = Default::default();
                let slot = Slot {
                    suffix: '$'.into(),
                    priority: DEFAULT_PRIORITY.into(),
                    bootability: Bootability::Retriable(DEFAULT_RETRIES.into()),
                };
                assert_eq!(
                    sb.set_oneshot_status(Some(OneShot::Continue(BootTarget::NormalBoot(slot)))),
                    Err(Error::NoSuchSlot(slot.suffix))
                );
            }

            #[test]
            fn test_set_oneshot_mistaken_recovery_slotted() {
                let mut sb: SlotBlock = Default::default();
                let slot = sb.slots_iter().next().unwrap();
                assert_eq!(
                    sb.set_oneshot_status(Some(OneShot::Continue(BootTarget::Recovery(Some(
                        slot
                    ))))),
                    Err(Error::PermissionDenied)
                );
            }
        }
    }
}
