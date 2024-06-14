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
use crate::{
    efi_call, map_efi_err, EfiEntry, EfiError, EfiResult, EFI_INVALID_PARAMETER,
    EFI_STATUS_BAD_BUFFER_SIZE, EFI_STATUS_BUFFER_TOO_SMALL,
};
use core::ptr::null_mut;
use core::slice::from_raw_parts;

/// GBL_IMAGE_LOADING_PROTOCOL
pub struct GblImageLoadingProtocol;

impl ProtocolInfo for GblImageLoadingProtocol {
    type InterfaceType = EfiImageLoadingProtocol;

    const GUID: EfiGuid =
        EfiGuid::new(0x26f4418b, 0x6cf1, 0x4543, [0x90, 0xbb, 0x55, 0xdd, 0x2c, 0x17, 0x57, 0x9c]);
}

/// Structure that represents a list of partitions
#[derive(Default)]
pub struct PartitionsList<'a> {
    len: usize,
    names_utf16: [Option<&'a [u16]>; GPT_PARTITIONS_MAX],
    // efi_entry: &'a EfiEntry,
}

impl PartitionsList {
    pub(crate) fn new(
        len: usize,
        names: *mut *mut u16, /*, efi_entry: &'a EfiEntry*/
    ) -> EfiResult<Self> {
        if number_of_partitions > GPT_PARTITIONS_MAX {
            return Err(EfiError::from(EFI_STATUS_BAD_BUFFER_SIZE));
        }

        if names.is_null() {
            return Err(EfiError::from(EFI_INVALID_PARAMETER));
        }

        let names = from_raw_parts(names, number_of_partitions);

        let partitions_list = Self { len: number_of_partitions, ..Default::default() };
        for (i, name) in names.iter().take(number_of_partitions).enumerate() {
            if name.is_null() {
                return Err(EfiError::from(EFI_INVALID_PARAMETER));
            }

            partitions_list.names_utf16[i] = from_raw_parts(name, GPT_PARTITION_NAME_MAX);
            todo!("figure out correct string length");
        }

        Ok(partitions_list)
    }
}

// Protocol interface wrappers.
impl Protocol<'_, GblImageLoadingProtocol> {
    /// Wrapper of `GBL_IMAGE_LOADING_PROTOCOL.get_buffer()`
    ///
    /// * Return
    /// Ok(Some(&[u8])) if buffer was successfully provided
    /// Ok(None) if buffer was not provided
    /// Err(EfiError::EFI_STATUS_BUFFER_TOO_SMALL) if provided buffer is too small
    /// Err(err) if `err` occurred
    pub fn get_buffer(&self, gbl_image_info: &GblImageInfo) -> EfiResult<Option<&mut [u8]>> {
        let gbl_buffer: GblBuffer = Default::default();
        // SAFETY:
        // `self.interface()?` guarantees self.interface is non-null and points to a valid object
        // established by `Protocol::new()`.
        // `self.interface` and `gbl_buffer` are input/output parameters, outlive the call and
        // will not be retained.
        unsafe {
            efi_call!(self.interface()?.get_buffer, self.interface, *gbl_image_info, gbl_buffer)?;
        }

        if gbl_buffer.Memory.is_null() {
            return Ok(None);
        }

        if gbl_buffer.SizeBytes < gbl_image_info.SizeBytes {
            return Err(EfiError::from(EFI_STATUS_BUFFER_TOO_SMALL));
        }

        // SAFETY:
        // `gbl_buffer.Memory` is guarantied to be not null (checked before)
        // This protocol is relying on EFI protocol implementation to provide valid buffer pointer
        // to memory region of size `gbl_buffer.SizeBytes`.
        unsafe {
            Ok(Some(core::slice::from_raw_parts_mut(
                gbl_buffer.Memory as *mut u8,
                gbl_buffer.SizeBytes,
            )))
        }
    }

    /// Wrapper of `GBL_IMAGE_LOADING_PROTOCOL.get_verify_partitions()`
    pub fn get_verify_partitions(&self) -> EfiResult<PartitionsList> {
        let number_of_partitions: usize = 0;
        let partition_names: *mut *mut u16 = null_mut();

        // SAFETY:
        // `self.interface()?` guarantees self.interface is non-null and points to a valid object
        // established by `Protocol::new()`.
        // `self.interface` is input parameter, outlives the call, and will not be retained.
        unsafe {
            efi_call!(
                self.interface()?.get_verify_partitions,
                self.interface,
                number_of_partitions,
                partition_names
            )?;
        }

        let partitions_list: PartitionsList =
            PartitionsList::new(number_of_partitions, partition_names)?;

        // GblImageLoadingProtocol* self, size_t NumberOfPartitions,
        // char16_t Partitions[][GPT_PARTITION_NAME_LENGTH_MAX]);
        Ok(partitions_list)
    }
}

// TODO drop list of partitions
