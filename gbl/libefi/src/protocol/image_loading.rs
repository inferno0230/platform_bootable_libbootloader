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

use crate::defs::{GblImageLoadingProtocol, EFI_STATUS_NOT_FOUND};
use crate::protocol::{Protocol, ProtocolInfo};
use crate::{efi_call, map_efi_err, EfiResult, Event};

/// GBL_IMAGE_LOADING_PROTOCOL
pub struct GblImageLoadingProtocol;

/// GBL_BUFFER
pub struct GblBuffer {
  EfiVirtualAddr* Memory;
  size_t SizeBytes;
}

/// GBL_IMAGE_INFO
pub struct GblImageInfo{
  char16_t ImageType[128];
}

impl ProtocolInfo for GblImageLoadingProtocol {
    type InterfaceType = GblImageLoadingProtocol;
}

// Protocol interface wrappers.
impl Protocol<'_, GblImageLoadingProtocol> {
    /// Wrapper of `GBL_IMAGE_LOADING_PROTOCOL.get_buffer()`
    pub fn get_buffer(&self, gbl_image: &GblImageInfo) -> EfiResult<GblBuffer> {
        GblBuffer gbl_buffer;
        // SAFETY:
        // `self.interface()?` guarantees self.interface is non-null and points to a valid object
        // established by `Protocol::new()`.
        // `self.interface` and `gbl_buffer` are input/output parameters, outlive the call and
        // will not be retained.
        unsafe {
            efi_call!(
                self.interface()?.get_buffer,
                self.interface,
                gbl_buffer,
                &mut gbl_buffer,
            )?;
        }
        Ok(gbl_buffer)
    }

    /// Wrapper of `GBL_IMAGE_LOADING_PROTOCOL.get_verify_partitions()`
    pub fn get_verify_partitions(&self) -> EfiResult<()> {
        // SAFETY:
        // `self.interface()?` guarantees self.interface is non-null and points to a valid object
        // established by `Protocol::new()`.
        // `self.interface` is input parameter, outlives the call, and will not be retained.
        unsafe { efi_call!(self.interface()?.get_verify_partitions, self.interface,) }
    }
}
