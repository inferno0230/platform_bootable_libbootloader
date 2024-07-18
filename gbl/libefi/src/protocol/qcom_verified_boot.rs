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

use crate::defs::{EfiGuid, EfiVerifiedBootProtocol, EFI_STATUS_NOT_FOUND};
use crate::protocol::{Protocol, ProtocolInfo};
use crate::{efi_call, map_efi_err, EfiResult};

pub struct QcomVerifiedBootProtocol;

impl ProtocolInfo for QcomVerifiedBootProtocol {
    type InterfaceType = EfiVerifiedBootProtocol;

    const GUID: EfiGuid =
        EfiGuid::new(0x8e5eff91, 0x21b6, 0x47d3, [0xaf, 0x2b, 0xc1, 0x5a, 0x1, 0xe0, 0x20, 0xec]);
}

impl<'a> Protocol<'a, QcomVerifiedBootProtocol> {

    pub fn send_milestone(&self) -> EfiResult<()> {
        unsafe {
            efi_call!(self.interface()?.VBSendMilestone, self.interface)?;
        }

        Ok(())
    }
}
