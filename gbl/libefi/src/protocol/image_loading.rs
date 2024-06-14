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

//! Rust wrapper for `EFI_IMAGE_LOADING_PROTOCOL`.

use crate::defs::{
    EfiGuid, EfiImageLoadingProtocol, GblBuffer, GblImageInfo, EFI_STATUS_NOT_FOUND,
    GPT_PARTITIONS_MAX,
};
use crate::protocol::{Protocol, ProtocolInfo};
use crate::{efi_call, map_efi_err, EfiError, EfiResult, EFI_STATUS_INVALID_PARAMETER};
use core::ptr::null_mut;

/// GBL_IMAGE_LOADING_PROTOCOL
pub struct GblImageLoadingProtocol;

impl ProtocolInfo for GblImageLoadingProtocol {
    type InterfaceType = EfiImageLoadingProtocol;

    const GUID: EfiGuid =
        EfiGuid::new(0x26f4418b, 0x6cf1, 0x4543, [0x90, 0xbb, 0x55, 0xdd, 0x2c, 0x17, 0x57, 0x9c]);
}

/// Structure that represents a list of partitions
#[derive(Default)]
pub struct PartitionsList {
    // names: [CStr16; GPT_PARTITIONS_MAX],
}

// impl PartitionsList {
//     pub(crate) fn new(names: *mut [u16], efi_entry: &'a EfiEntry) -> Self {
// if names.iter().any(|name| name.is_null()) {
// }

// if text.is_null() {
//     return Self { text: None, efi_entry: efi_entry };
// }

// let mut len: usize = 0;
// // SAFETY: UEFI text is NULL terminated.
// while unsafe { *text.add(len) } != 0 {
//     len += 1;
// }
// Self {
//     // SAFETY: Pointer is confirmed non-null with known length at this point.
//     text: Some(unsafe { core::slice::from_raw_parts(text, len) }),
//     efi_entry: efi_entry,
// }
// }
// }

// Protocol interface wrappers.
impl Protocol<'_, GblImageLoadingProtocol> {
    /// Wrapper of `GBL_IMAGE_LOADING_PROTOCOL.get_buffer()`
    pub fn get_buffer(&self, gbl_image_info: &GblImageInfo) -> EfiResult<GblBuffer> {
        let gbl_buffer: GblBuffer = Default::default();
        // SAFETY:
        // `self.interface()?` guarantees self.interface is non-null and points to a valid object
        // established by `Protocol::new()`.
        // `self.interface` and `gbl_buffer` are input/output parameters, outlive the call and
        // will not be retained.
        unsafe {
            efi_call!(self.interface()?.get_buffer, self.interface, *gbl_image_info, gbl_buffer,)?;
        }
        Ok(gbl_buffer)
    }

    /// Wrapper of `GBL_IMAGE_LOADING_PROTOCOL.get_verify_partitions()`
    pub fn get_verify_partitions(&self) -> EfiResult<PartitionsList> {
        let number_of_partitions: usize = 0;
        let partitions_list: PartitionsList = Default::default();
        let partitions: *mut *mut u16 = null_mut();

        // SAFETY:
        // `self.interface()?` guarantees self.interface is non-null and points to a valid object
        // established by `Protocol::new()`.
        // `self.interface` is input parameter, outlives the call, and will not be retained.
        unsafe {
            efi_call!(
                self.interface()?.get_verify_partitions,
                self.interface,
                number_of_partitions,
                partitions
            )?;
        }

        if number_of_partitions > GPT_PARTITIONS_MAX {
            return Err(EfiError::from(EFI_STATUS_INVALID_PARAMETER));
        }

        // GblImageLoadingProtocol* self, size_t NumberOfPartitions,
        // char16_t Partitions[][GPT_PARTITION_NAME_LENGTH_MAX]);
        Ok(partitions_list)
    }
}

// TODO drop list of partitions
