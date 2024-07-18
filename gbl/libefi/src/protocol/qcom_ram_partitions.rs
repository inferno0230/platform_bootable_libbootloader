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

#![allow(missing_docs)]

use crate::defs::{EfiGuid, EfiRamPartitionProtocol, RamPartitionEntry, EFI_STATUS_NOT_FOUND};
use crate::protocol::{Protocol, ProtocolInfo};
use crate::{efi_call, efi_print, efi_println, map_efi_err, EfiEntry, EfiResult};

use core::fmt::Write;
use core::ptr;

use alloc::vec::Vec;

pub struct QcomRamPartitionProtocol;

impl ProtocolInfo for QcomRamPartitionProtocol {
    type InterfaceType = EfiRamPartitionProtocol;

    const GUID: EfiGuid =
        EfiGuid::new(0x5172FFB5, 0x4253, 0x7D51, [0xC6, 0x41, 0xA7, 0x01, 0xF9, 0x73, 0x10, 0x3C]);
}

impl<'a> Protocol<'a, QcomRamPartitionProtocol> {
    pub fn get_ram_partitions(&self, efi_entry: &EfiEntry) -> EfiResult<Vec<RamPartitionEntry>> {
        let mut count: u32 = 0;
        let _ = unsafe {
            efi_call!(
                self.interface()?.get_ram_partitions,
                self.interface,
                ptr::null_mut(),
                &mut count
            )
        };
        efi_println!(&efi_entry, "after first get_ram_partitions {}", count);

        let mut result: Vec<RamPartitionEntry> = Vec::with_capacity(count as usize);
        result.resize(count as usize, RamPartitionEntry { available_length: 0, base: 0 });
        match unsafe {
            efi_call!(
                self.interface()?.get_ram_partitions,
                self.interface,
                result.as_mut_ptr(),
                &mut count
            )
        } {
            Ok(()) => Ok(result),
            Err(e) => Err(e),
        }
    }
}
