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

//! Implements [Gbl::Ops] for the EFI environment.

use crate::{
    efi_blocks::EfiMultiBlockDevices,
    error::GblEfiError,
    utils::{get_efi_fdt, wait_key_stroke},
};
use core::{ffi::CStr, fmt::Write};
use efi::{efi_print, efi_println, EfiEntry};
use fdt::Fdt;
use libgbl::{
    slots::{BootToken, Cursor},
    BootImages, GblOps, GblOpsError, Result as GblResult,
};
use zbi::ZbiContainer;

pub struct Ops<'a, 'b> {
    pub efi_entry: &'a EfiEntry,
    pub blks: Option<&'b mut EfiMultiBlockDevices<'a>>,
}

impl<'a> Ops<'a, '_> {
    fn get_blks_checked(&mut self) -> Result<&mut EfiMultiBlockDevices<'a>, GblOpsError> {
        Ok(*self.blks.as_mut().ok_or("Blocks not available")?)
    }
}

// TODO(b/355217848): figure out a better way to propagate the error type we actually want;
// filtering our EFI errors through `GblOpsError` loses information.
impl From<GblEfiError> for GblOpsError {
    fn from(_: GblEfiError) -> GblOpsError {
        GblOpsError(Some("EFI error during GBL callback"))
    }
}

impl GblOps for Ops<'_, '_> {
    fn console_out(&mut self) -> Option<&mut dyn Write> {
        unimplemented!();
    }

    fn should_stop_in_fastboot(&mut self) -> Result<bool, GblOpsError> {
        // TODO(b/349829690): also query GblSlotProtocol.get_boot_reason() for board-specific
        // fastboot triggers.
        efi_println!(self.efi_entry, "Press Backspace to enter fastboot");
        let found = wait_key_stroke(self.efi_entry, '\x08', 2000);
        if matches!(found, Ok(true)) {
            efi_println!(self.efi_entry, "Backspace pressed, entering fastboot");
        }
        Ok(found?)
    }

    fn preboot(&mut self, _: BootImages) -> Result<(), GblOpsError> {
        unimplemented!();
    }

    async fn read_from_partition(
        &mut self,
        part: &str,
        off: u64,
        out: &mut [u8],
    ) -> Result<(), GblOpsError> {
        self.get_blks_checked()?
            .read_gpt_partition(part, off, out)
            .await
            .map_err(|_| "Read failed".into())
    }

    async fn write_to_partition(
        &mut self,
        part: &str,
        off: u64,
        data: &mut [u8],
    ) -> Result<(), GblOpsError> {
        self.get_blks_checked()?
            .write_gpt_partition(part, off, data)
            .await
            .map_err(|_| "Write failed".into())
    }

    fn partition_size(&mut self, part: &str) -> Result<Option<u64>, GblOpsError> {
        Ok(self.get_blks_checked()?.find_partition(part).and_then(|v| Ok(v.size()?)).ok())
    }

    fn zircon_add_device_zbi_items(
        &mut self,
        container: &mut ZbiContainer<&mut [u8]>,
    ) -> Result<(), GblOpsError> {
        // TODO(): Switch to use OS configuration protocol once it is implemented on existing platforms such as VIM3.
        match get_efi_fdt(&self.efi_entry) {
            Some((_, fdt_bytes)) => {
                let fdt = Fdt::new(fdt_bytes).map_err(|_| "Invalid FDT")?;
                match fdt.get_property("zircon", CStr::from_bytes_with_nul(b"zbi-blob\0").unwrap()) {
                    Ok(blob) => {
                        Ok(container.extend_unaligned(blob).map_err(|_| "Failed to append ZBI items")?)
                    }
                    _ => Ok(()),
                }
            }
            _ => Ok(()),
        }
    }

    fn do_fastboot<B: gbl_storage::AsBlockDevice>(&self, _: &mut Cursor<B>) -> GblResult<()> {
        unimplemented!();
    }

    fn load_slot_interface<'a, B: gbl_storage::AsBlockDevice>(
        &'a mut self,
        _: &'a mut B,
        _: BootToken,
    ) -> GblResult<Cursor<'a, B>> {
        unimplemented!();
    }
}
