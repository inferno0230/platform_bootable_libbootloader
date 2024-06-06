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

use crate::defs::{
    EfiBootReason, EfiGblSlotInfo, EfiGblSlotMetadataBlock, EfiGblSlotProtocol, EfiGuid,
    EfiUnbootableReason, EFI_STATUS_INVALID_PARAMETER, EFI_STATUS_NOT_FOUND,
};
use crate::protocol::{Protocol, ProtocolInfo};
use crate::{efi_call, map_efi_err, EfiResult};

pub struct ABSlotProtocol;

impl ProtocolInfo for ABSlotProtocol {
    type InterfaceType = EfiGblSlotProtocol;

    const GUID: EfiGuid =
        EfiGuid::new(0xDEADBEEF, 0xCAFE, 0xD00D, [0xCA, 0xBB, 0xA6, 0xE5, 0xCA, 0xBB, 0xA6, 0xE5]);
}

impl<'a> Protocol<'a, ABSlotProtocol> {
    pub fn load_boot_data(&self) -> EfiResult<EfiGblSlotMetadataBlock> {
        let mut block: EfiGblSlotMetadataBlock = Default::default();
        // SAFETY:
        // `self.interface()?` guarantees self.interface is non-null and points to a valid object
        // established by `Protocol::new()`.
        // `self.interface` is an input parameter and will not be retained. It outlives the call.
        // `block` is an output parameter and will not be retained. It outlives the call.
        unsafe {
            efi_call!(self.interface()?.load_boot_data, self.interface, (&mut block).as_mut_ptr())?
        }
        Ok(block)
    }

    pub fn get_slot_info(&self, idx: usize) -> EfiResult<EfiGblSlotInfo> {
        let mut info: EfiGblSlotInfo = Default::default();
        // SAFETY:
        // `self.interface()?` guarantees self.interface is non-null and points to a valid object
        // established by `Protocol::new()`.
        // `self.interface` is an input parameter and will not be retained. It outlives the call.
        // `info` is an output parameter and will not be retained. It outlives the call.
        unsafe {
            efi_call!(
                self.interface()?.get_slot_info,
                self.interface,
                idx as u8,
                (&mut info).as_mut_ptr()
            )?
        }
        Ok(info)
    }

    pub fn get_current_slot(&self) -> EfiResult<EfiGblSlotInfo> {
        let mut info: EfiGblSlotInfo = Default::default();
        // SAFETY:
        // `self.interface()?` guarantees self.interface is non-null and points to a valid object
        // established by `Protocol::new()`.
        // `self.interface` is an input parameter and will not be retained. It outlives the call.
        // `info` is an output parameter and will not be retained. It outlives the call.
        unsafe {
            efi_call!(self.interface()?.get_current_slot, self.interface, (&mut info).as_mut_ptr())?
        }
        Ok(info)
    }

    pub fn set_active_slot(&self, idx: usize) -> EfiResult<()> {
        // SAFETY:
        // `self.interface()?` guarantees self.interface is non-null and points to a valid object
        // established by `Protocol::new()`.
        // `self.interface` is an input parameter and will not be retained. It outlives the call.
        unsafe { efi_call!(self.interface()?.set_active_slot, self.interface, idx as u8) }
    }

    pub fn set_slot_unbootable(&self, idx: usize, reason: EfiUnbootableReason) -> EfiResult<()> {
        // SAFETY:
        // `self.interface()?` guarantees self.interface is non-null and points to a valid object
        // established by `Protocol::new()`.
        // `self.interface` is an input parameter and will not be retained. It outlives the call.
        unsafe {
            efi_call!(self.interface()?.set_slot_unbootable, self.interface, idx as u8, reason)
        }
    }

    pub fn mark_boot_attempt(&self) -> EfiResult<()> {
        // SAFETY:
        // `self.interface()?` guarantees self.interface is non-null and points to a valid object
        // established by `Protocol::new()`.
        // `self.interface` is an input parameter and will not be retained. It outlives the call.
        unsafe { efi_call!(self.interface()?.mark_boot_attempt, self.interface) }
    }

    pub fn reinitialize(&self) -> EfiResult<()> {
        // SAFETY:
        // `self.interface()?` guarantees self.interface is non-null and points to a valid object
        // established by `Protocol::new()`.
        // `self.interface` is an input parameter and will not be retained. It outlives the call.
        unsafe { efi_call!(self.interface()?.reinitialize, self.interface) }
    }

    pub fn get_boot_reason(&self, subreason: &mut [u8]) -> EfiResult<(EfiBootReason, usize)> {
        let mut reason: EfiBootReason;
        let mut subreason_size = subreason.len();
        // SAFETY:
        // `self.interface()?` guarantees self.interface is non-null and points to a valid object
        // established by `Protocol::new()`.
        // `self.interface` is an input parameter and will not be retained. It outlives the call.
        // `reason` is an output parameter. It is not retained, and it outlives the call.
        // `subreason_size` is an in-out parameter. It is not retained, and it outlives the call.
        // `subreason` remains valid during the call.
        unsafe {
            efi_call!(
                self.interface()?.get_boot_reason,
                self.interface,
                (&mut reason).as_mut_ptr(),
                (&mut subreason_size).as_mut_ptr(),
                subreason.as_mut_ptr(),
            )
        }
        Ok((reason, subreason_size))
    }

    pub fn set_boot_reason(&self, reason: EfiBootReason, subreason: &[u8]) -> EfiResult<()> {
        // SAFETY:
        // `self.interface()?` guarantees self.interface is non-null and points to a valid object
        // established by `Protocol::new()`.
        // `self.interface` is an input parameter and will not be retained. It outlives the call.
        // `subreason` is not modified or retained. It outlives the call. It must be mut for the signature.
        unsafe {
            efi_call!(
                self.interface()?.set_boot_reason,
                self.interface,
                reason,
                subreason.len(),
                subreason.as_ptr() as *mut _
            )
        }
    }

    pub fn flush(&self) -> EfiResult<()> {
        // SAFETY:
        // `self.interface()?` guarantees self.interface is non-null and points to a valid object
        // established by `Protocol::new()`.
        // `self.interface` is an input parameter and will not be retained. It outlives the call.
        unsafe { efi_call!(self.interface()?.flush, self.interface) }
    }

    pub fn revision(&self) -> EfiResult<u8> {
        Ok(self.interface()?.revision)
    }
}
