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

extern crate efi;

use super::{
    BootTarget, BootToken, Bootability, Error, Manager, OneShot, RecoveryTarget, Slot,
    SlotIterator, Suffix, Tries, UnbootableReason,
};
use efi::defs::{
    EfiGblSlotInfo, EfiUnbootableReason, EFI_BOOT_REASON_BOOTLOADER,
    EFI_BOOT_REASON_EMPTY_EFI_BOOT_REASON, EFI_BOOT_REASON_RECOVERY,
    EFI_UNBOOTABLE_REASON_NO_MORE_TRIES, EFI_UNBOOTABLE_REASON_SYSTEM_UPDATE,
    EFI_UNBOOTABLE_REASON_USER_REQUESTED, EFI_UNBOOTABLE_REASON_VERIFICATION_FAILURE,
};
use efi::protocol::{ab_slot, Protocol};
use efi::ErrorTypes;

const SUBREASON_BUF_LEN: usize = 64;

struct ABManager<'a> {
    protocol: Protocol<'a, ab_slot::GblSlotProtocol>,
    boot_token: Option<BootToken>,
}

impl<'a> ABManager<'a> {
    fn new(protocol: Protocol<'a, ab_slot::GblSlotProtocol>, boot_token: BootToken) -> Self {
        Self { protocol, boot_token: Some(boot_token) }
    }
}

impl From<EfiUnbootableReason> for UnbootableReason {
    fn from(reason: EfiUnbootableReason) -> Self {
        match reason {
            EFI_UNBOOTABLE_REASON_NO_MORE_TRIES => UnbootableReason::NoMoreTries,
            EFI_UNBOOTABLE_REASON_SYSTEM_UPDATE => UnbootableReason::SystemUpdate,
            EFI_UNBOOTABLE_REASON_USER_REQUESTED => UnbootableReason::UserRequested,
            EFI_UNBOOTABLE_REASON_VERIFICATION_FAILURE => UnbootableReason::VerificationFailure,
            _ => UnbootableReason::Unknown,
        }
    }
}

impl TryFrom<EfiGblSlotInfo> for Slot {
    type Error = Error;
    fn try_from(info: EfiGblSlotInfo) -> Result<Self, Error> {
        Ok(Slot {
            suffix: info.suffix.try_into()?,
            priority: info.priority.into(),
            bootability: match (info.successful, info.tries) {
                (s, _) if s != 0 => Bootability::Successful,
                (0, t) if t > 0 => Bootability::Retriable(info.tries.into()),
                _ => Bootability::Unbootable(info.unbootable_reason.into()),
            },
        })
    }
}

impl super::private::SlotGet for ABManager<'_> {
    fn get_slot_by_number(&self, number: usize) -> Result<Slot, Error> {
        let idx = u8::try_from(number).or(Err(Error::BadSlotIndex(number)))?;
        let info = self.protocol.get_slot_info(idx).map_err(|e| match e.err() {
            ErrorTypes::Unknown => Error::Other,
            _ => Error::BadSlotIndex(number),
        })?;
        Slot::try_from(info)
    }
}

impl Manager for ABManager<'_> {
    fn get_boot_target(&self) -> BootTarget {
        let slot = self.get_slot_last_set_active();
        let mut subreason = [0u8; SUBREASON_BUF_LEN];
        let (reason, _) = self.protocol.get_boot_reason(subreason.as_mut_slice()).unwrap();
        // Don't currently care about the subreason
        // CStr::from_bytes_until_nul(&subreason[..strlen]).unwrap()
        if reason == EFI_BOOT_REASON_RECOVERY {
            BootTarget::Recovery(RecoveryTarget::Slotted(slot))
        } else {
            BootTarget::NormalBoot(slot)
        }
    }

    fn slots_iter(&self) -> SlotIterator {
        SlotIterator::new(self)
    }

    fn get_slot_last_set_active(&self) -> Slot {
        // TODO: Do something more explicit to trigger the panic
        Slot::try_from(self.protocol.get_current_slot().unwrap()).unwrap()
    }

    fn mark_boot_attempt(&mut self) -> Result<BootToken, Error> {
        self.protocol.mark_boot_attempt().or(Err(Error::OperationProhibited))?;
        self.boot_token.take().ok_or(Error::OperationProhibited)
    }

    fn set_active_slot(&mut self, slot_suffix: Suffix) -> Result<(), Error> {
        let idx: u8 = self
            .slots_iter()
            .position(|s| s.suffix == slot_suffix)
            .ok_or(Error::NoSuchSlot(slot_suffix))?
            .try_into()
            // This 'or' is technically unreachable because the protocol
            // can't give us an index larger than a u8.
            .or(Err(Error::Other))?;
        self.protocol.set_active_slot(idx).or(Err(Error::Other))
    }

    fn set_slot_unbootable(
        &mut self,
        slot_suffix: Suffix,
        reason: UnbootableReason,
    ) -> Result<(), Error> {
        let idx: u8 = self
            .slots_iter()
            .position(|s| s.suffix == slot_suffix)
            .ok_or(Error::NoSuchSlot(slot_suffix))?
            .try_into()
            // This 'or' is technically unreachable because the protocol
            // can't give us an index larger than a u8.
            .or(Err(Error::Other))?;
        self.protocol.set_slot_unbootable(idx, u8::from(reason).into()).or(Err(Error::Other))
    }

    fn get_max_retries(&self) -> Tries {
        let block = self.protocol.load_boot_data().unwrap();
        block.max_retries.into()
    }

    fn get_oneshot_status(&self) -> Option<OneShot> {
        let mut subreason = [0u8; SUBREASON_BUF_LEN];
        let (reason, _) = self.protocol.get_boot_reason(subreason.as_mut_slice()).ok()?;
        // Currently we only care if the primary boot reason is BOOTLOADER.
        // CStr::from_bytes_until_nul(&subreason[..strlen]).ok()?
        match reason {
            EFI_BOOT_REASON_BOOTLOADER => Some(OneShot::Bootloader),
            _ => None,
        }
    }

    fn set_oneshot_status(&mut self, os: OneShot) -> Result<(), Error> {
        // Android doesn't have a concept of OneShot to recovery,
        // and the subreason shouldn't matter.
        match os {
            OneShot::Bootloader => {
                self.protocol.set_boot_reason(EFI_BOOT_REASON_BOOTLOADER, &[]).or(Err(Error::Other))
            }
            _ => Err(Error::OperationProhibited),
        }
    }

    fn clear_oneshot_status(&mut self) {
        let mut subreason = [0u8; SUBREASON_BUF_LEN];
        // Only clear if the boot reason is the one we care about.
        // CStr::from_bytes_until_nul(&subreason[..strlen]).or(Err(Error::Other))?
        if let Ok((EFI_BOOT_REASON_BOOTLOADER, _)) =
            self.protocol.get_boot_reason(subreason.as_mut_slice())
        {
            let _ = self.protocol.set_boot_reason(EFI_BOOT_REASON_EMPTY_EFI_BOOT_REASON, &[]);
        }
    }

    fn write_back<B: gbl_storage::AsBlockDevice>(&mut self, _: &mut B) {
        // Note: unwrap instead of swallowing the error.
        // It is important that changes are not silently dropped.
        self.protocol.flush().unwrap();
    }
}
