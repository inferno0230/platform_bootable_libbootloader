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

//! Rust wrapper for `GBL_EFI_AVB_PROTOCOL`.

use crate::efi_call;
use crate::protocol::{Protocol, ProtocolInfo};
use core::ffi::c_void;
use efi_types::{EfiGuid, GblEfiAvbDeviceState, GblEfiAvbProtocol};
use liberror::Result;

/// `GBL_EFI_AVB_PROTOCOL` implementation.
pub struct GblAvbProtocol;

impl ProtocolInfo for GblAvbProtocol {
    type InterfaceType = GblEfiAvbProtocol;

    const GUID: EfiGuid =
        EfiGuid::new(0x6bc66b9a, 0xd5c9, 0x4c02, [0x9d, 0xa9, 0x50, 0xaf, 0x19, 0x8d, 0x91, 0x2c]);
}

// Protocol interface wrappers.
impl Protocol<'_, GblAvbProtocol> {
    /// Wraps `GBL_EFI_AVB_PROTOCOL.initialize()`.
    pub fn initialize(&self, user_data: *mut *mut c_void) -> Result<()> {
        // SAFETY:
        // * `self.interface()?` guarantees self.interface is non-null and points to a valid object
        //   established by `Protocol::new()`.
        // * `user_data` is a valid non-null pointer.
        unsafe { efi_call!(self.interface()?.initialize, self.interface, user_data) }
    }

    /// Wraps `GBL_EFI_AVB_PROTOCOL.read_is_custom_key_used`.
    pub fn read_is_custom_key_used(&self, user_data: *mut c_void) -> Result<bool> {
        let mut is_custom_key = false;
        // SAFETY:
        // * `self.interface()?` guarantees self.interface is non-null and points to a valid object
        //   established by `Protocol::new()`.
        // * `user_data` is a valid pointer (allowed to be null).
        // * `custom_key_used` non-null available to write boolean pointer.
        unsafe {
            efi_call!(
                self.interface()?.read_is_custom_key_used,
                self.interface,
                user_data,
                &mut is_custom_key as *mut _
            )?
        }

        Ok(is_custom_key)
    }

    /// Wraps `GBL_EFI_AVB_PROTOCOL.set_device_state()`.
    pub fn set_device_state(
        &self,
        user_data: *mut c_void,
        state: &GblEfiAvbDeviceState,
    ) -> Result<()> {
        // SAFETY:
        // * `self.interface()?` guarantees self.interface is non-null and points to a valid object
        //   established by `Protocol::new()`.
        // * `user_data` is a valid pointer (allowed to be null).
        // * `state` pointer used only within the call.
        unsafe {
            efi_call!(
                self.interface()?.set_device_state,
                self.interface,
                user_data,
                state as *const _
            )
        }
    }

    /// Wraps `GBL_EFI_AVB_PROTOCOL.uninitialize()`.
    pub fn uninitialize(&self, user_data: *mut c_void) -> Result<()> {
        // SAFETY:
        // * `self.interface()?` guarantees self.interface is non-null and points to a valid object
        //   established by `Protocol::new()`.
        // * `user_data` is a valid pointer (allowed to be null).
        unsafe { efi_call!(self.interface()?.uninitialize, self.interface, user_data) }
    }
}

#[cfg(test)]
mod test {
    // TODO/WIP: Add once approved
}
