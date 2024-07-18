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

use crate::defs::{EfiGuid, EfiScmProtocol, EFI_STATUS_NOT_FOUND};
use crate::protocol::{Protocol, ProtocolInfo};
use crate::{efi_call, efi_print, efi_println, map_efi_err, EfiEntry, EfiResult};

use core::fmt::Write;
use core::mem::size_of;
use core::mem::ManuallyDrop;
use core::slice;

use zerocopy::{FromBytes, FromZeroes, Ref};

pub struct QcomScmProtocol;

impl ProtocolInfo for QcomScmProtocol {
    type InterfaceType = EfiScmProtocol;

    const GUID: EfiGuid =
        EfiGuid::new(0x77ed108d, 0x8524, 0x4b8b, [0x9d, 0x2e, 0x34, 0x98, 0x7a, 0xec, 0xb9, 0xc1]);
}

const HYP_MAX_NUM_DTBOS: usize = 4;

#[repr(C, packed)]
#[derive(FromBytes, FromZeroes)]
pub struct LinuxAarch64 {
    pub dtbo_base: u64,
    pub dtbo_size: u64,
}

#[repr(C)]
#[derive(FromBytes, FromZeroes)]
pub union VmInfoUnion {
    pub linux_aarch64: ManuallyDrop<[LinuxAarch64; HYP_MAX_NUM_DTBOS as usize]>,
    pub vm_info: [u32; 16],
}

#[repr(C, packed)]
#[derive(FromBytes, FromZeroes)]
pub struct PrimaryVmInfo {
    pub vm_type: u32,
    pub num_dtbos: u32,
    pub info: VmInfoUnion,
}

#[repr(C, packed)]
#[derive(FromBytes, FromZeroes)]
pub struct HypBootInfo {
    pub hyp_bootinfo_magic: u32,
    pub hyp_bootinfo_version: u32,
    pub hyp_bootinfo_size: u32,
    pub pil_enable: u32,
    pub primary_vm_info: PrimaryVmInfo,
}

impl HypBootInfo {
    /// Cast a bytes into a reference of FDT header
    pub fn from_bytes_ref(buffer: &[u8]) -> EfiResult<&HypBootInfo> {
        Ok(Ref::<_, HypBootInfo>::new_from_prefix(buffer).unwrap().0.into_ref())
    }
}

fn offset_to_u8_buffer(start_address: usize, len: usize) -> &'static mut [u8] {
    unsafe {
        // Create a raw pointer to the offset
        let ptr = start_address as *mut u8;
        // Create a slice from the raw pointer and the length
        slice::from_raw_parts_mut(ptr, len)
    }
}

impl<'a> Protocol<'a, QcomScmProtocol> {
    pub fn get_hyp_boot_info(&self, efi_entry: &EfiEntry) -> EfiResult<&HypBootInfo> {
        let mut parameters: [u64; 10] = [0; 10];
        let mut results: [u64; 4] = [0; 4];

        unsafe {
            efi_call!(
                self.interface()?.scm_sip_sys_call,
                self.interface,
                33555977, // HYP_INFO_GET_HYP_DTB_ADDRESS_ID
                0,        // HYP_INFO_GET_HYP_DTB_ADDRESS_ID_PARAM_ID
                parameters.as_mut_ptr(),
                results.as_mut_ptr()
            )?;
        }

        efi_println!(&efi_entry, "HYP_INFO_GET_HYP_DTB_ADDRESS_ID call result[1]: {}", results[1]);

        let boot_info_buffer =
            offset_to_u8_buffer(results[1].try_into().unwrap(), size_of::<HypBootInfo>());
        // let boot_info = HypBootInfo::from_bytes_ref(boot_info_buffer)?;
        // let magic = boot_info.hyp_bootinfo_magic;

        // efi_println!(&efi_entry, "Boot info magic: {}", magic);

        HypBootInfo::from_bytes_ref(boot_info_buffer)
    }
}
