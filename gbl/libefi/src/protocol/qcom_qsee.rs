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

use crate::defs::{EfiGuid, EfiQcomQseeProtocol, EFI_STATUS_NOT_FOUND};
use crate::protocol::{Protocol, ProtocolInfo};
use crate::{efi_call, map_efi_err, EfiResult};

use alloc::ffi::CString;

use core::mem::{size_of, MaybeUninit};
use core::ptr::addr_of;

use zerocopy::{AsBytes, FromBytes, FromZeroes};

pub struct QcomQseeProtocol;

impl ProtocolInfo for QcomQseeProtocol {
    type InterfaceType = EfiQcomQseeProtocol;

    const GUID: EfiGuid =
        EfiGuid::new(0xa74862ce, 0x680f, 0x4fe1, [0xa3, 0x11, 0xdf, 0x41, 0xf4, 0x3, 0x3, 0x91]);
}

pub const AVB_SHA256_DIGEST_SIZE: usize = 32;

macro_rules! field_offset {
    ($struct:ty, $field:ident) => {{
        let uninit = MaybeUninit::<$struct>::uninit();
        let base_ptr = uninit.as_ptr();
        let field_ptr = unsafe { addr_of!((*base_ptr).$field) };
        field_ptr as usize - base_ptr as usize
    }};
}

#[repr(C, packed)]
#[derive(Debug, Copy, Clone, AsBytes, FromBytes, FromZeroes, PartialEq)]
struct KMRsp {
    status: i32,
}

#[repr(C, packed)]
#[derive(Debug, Copy, Clone, AsBytes, FromBytes, FromZeroes, PartialEq)]
struct KMSetRotReq {
    cmd_id: u32,
    rot_offset: u32,
    rot_size: u32,
    rot_digest: [u8; AVB_SHA256_DIGEST_SIZE],
}

#[repr(C, packed)]
#[derive(Debug, Copy, Clone, AsBytes, FromBytes, FromZeroes, PartialEq)]
pub struct KMBootState {
    pub is_unlocked: u32,
    pub public_key: [u8; AVB_SHA256_DIGEST_SIZE],
    pub color: u32,
    pub system_version: u32,
    pub system_security_level: u32,
}

#[repr(C, packed)]
#[derive(Debug, Copy, Clone, AsBytes, FromBytes, FromZeroes, PartialEq)]
struct KMSetBootStateReq {
    cmd_id: u32,
    version: u32,
    offset: u32,
    size: u32,
    boot_state: KMBootState,
}

// Protocol interface wrappers.\
impl<'a> Protocol<'a, QcomQseeProtocol> {
    fn send_cmd(
        &self,
        handle: u32,
        send_buffer: &mut [u8],
        send_buffer_len: u32,
        response_buffer: &mut [u8],
        response_buffer_len: u32,
    ) -> EfiResult<()> {
        unsafe {
            efi_call!(
                self.interface()?.send_cmd,
                self.interface,
                handle,
                send_buffer.as_mut_ptr() as *mut _,
                send_buffer_len,
                response_buffer.as_mut_ptr() as *mut _,
                response_buffer_len
            )
        }
    }

    pub fn start_app(&self, app_name: &str) -> EfiResult<u32> {
        let mut handle: u32 = 0;
        match unsafe {
            efi_call!(
                self.interface()?.start_app,
                self.interface,
                CString::new(app_name).unwrap().as_bytes_with_nul().as_ptr(),
                &mut handle
            )
        } {
            Ok(()) => Ok(handle),
            Err(e) => Err(e),
        }
    }

    pub fn set_boot_state(&self, handle: u32, state: &KMBootState) -> EfiResult<()> {
        let mut req = KMSetBootStateReq {
            cmd_id: 520, // KEYMASTER_SET_BOOT_STATE
            version: 0,
            offset: (field_offset!(KMSetBootStateReq, boot_state)).try_into().unwrap(),
            size: size_of::<KMBootState>().try_into().unwrap(),
            boot_state: *state,
        };
        let mut rsp = KMRsp { status: 0 };

        let req_bytes: &mut [u8] = req.as_bytes_mut();
        let rsp_bytes: &mut [u8] = rsp.as_bytes_mut();

        self.send_cmd(
            handle,
            req_bytes,
            req_bytes.len().try_into().unwrap(),
            rsp_bytes,
            rsp_bytes.len().try_into().unwrap(),
        )
    }

    pub fn set_rot(&self, handle: u32, rot: [u8; AVB_SHA256_DIGEST_SIZE]) -> EfiResult<()> {
        let mut req = KMSetRotReq {
            cmd_id: 513, // KEYMASTER_SET_ROT
            rot_offset: (field_offset!(KMSetRotReq, rot_digest)).try_into().unwrap(),
            rot_size: (size_of::<u8>() * AVB_SHA256_DIGEST_SIZE).try_into().unwrap(),
            rot_digest: rot,
        };
        let mut rsp = KMRsp { status: 0 };

        let req_bytes: &mut [u8] = req.as_bytes_mut();
        let rsp_bytes: &mut [u8] = rsp.as_bytes_mut();

        self.send_cmd(
            handle,
            req_bytes,
            req_bytes.len().try_into().unwrap(),
            rsp_bytes,
            rsp_bytes.len().try_into().unwrap(),
        )
    }

    pub fn shutdown_app(&self, handle: u32) -> EfiResult<()> {
        unsafe { efi_call!(self.interface()?.shutdown_app, self.interface, handle) }
    }
}
