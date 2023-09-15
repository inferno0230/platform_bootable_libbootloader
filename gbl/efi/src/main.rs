// Copyright 2023, The Android Open Source Project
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

#![no_std]
#![no_main]

#[cfg(target_arch = "riscv64")]
mod riscv64;

use core::fmt::Write;
use core::panic::PanicInfo;
use gbl_storage::{BlockDevice, Gpt, StorageError};

use efi::defs::*;
use efi::*;

// For `vec!` macro
#[macro_use]
extern crate alloc;

/// Store a global instance of EfiEntry
static mut EFI_ENTRY_DATA: EfiEntry = EfiEntry::null();

fn efi_entry() -> &'static EfiEntry {
    // SAFETY: EFI application is single thread only. Safe to access global variable.
    unsafe { &EFI_ENTRY_DATA }
}

// Implement a block device on top of BlockIoProtocol
struct EfiBlockDevice<'a>(Protocol<'a, BlockIoProtocol>);

impl gbl_storage::BlockDevice for EfiBlockDevice<'_> {
    fn block_size(&mut self) -> u64 {
        self.0.media().unwrap().block_size as u64
    }

    fn num_blocks(&mut self) -> u64 {
        (self.0.media().unwrap().last_block + 1) as u64
    }

    fn alignment(&mut self) -> u64 {
        core::cmp::max(1, self.0.media().unwrap().io_align as u64)
    }

    fn read_blocks(&mut self, blk_offset: u64, out: &mut [u8]) -> bool {
        self.0.read_blocks(blk_offset as u64, out).is_ok()
    }

    fn write_blocks(&mut self, blk_offset: u64, data: &[u8]) -> bool {
        self.0.write_blocks(blk_offset as u64, data).is_ok()
    }
}

/// Helper macro for printing message via EFI_SIMPLE_TEXT_OUTPUT_PROTOCOL in
/// EFI_SYSTEM_TABLE.ConOut.
#[macro_export]
macro_rules! efi_print {
    ( $( $x:expr ),* ) => {
        write!(efi_entry().system_table().con_out().unwrap(), $($x,)*).unwrap()
    };
}

#[derive(Debug)]
struct GblEfiError(Option<StorageError>, Option<efi::EfiError>);

impl From<gbl_storage::StorageError> for GblEfiError {
    fn from(error: StorageError) -> GblEfiError {
        GblEfiError(Some(error), None)
    }
}

impl From<efi::EfiError> for GblEfiError {
    fn from(error: efi::EfiError) -> GblEfiError {
        GblEfiError(None, Some(error))
    }
}

fn get_device_path(handle: EfiHandle) -> Result<DevicePathText<'static>, GblEfiError> {
    let bs = efi_entry().system_table().boot_services();
    let path = bs.open_protocol::<DevicePathProtocol>(handle)?;
    let path_to_text = bs.locate_protocol::<DevicePathToTextProtocol>()?;
    Ok(path_to_text.convert_device_path_to_text(&path, false, false)?)
}

fn main(
    image_handle: *mut core::ffi::c_void,
    systab_ptr: *mut EfiSystemTable,
) -> Result<(), GblEfiError> {
    // SAFETY: EFI application is single thread only. Safe to access global variable.
    unsafe { EFI_ENTRY_DATA = init_efi_entry(image_handle, systab_ptr) };

    efi_print!("\n\n****Rust EFI Application****\n\n");

    let bs = efi_entry().system_table().boot_services();
    let loaded_image = bs.open_protocol::<LoadedImageProtocol>(efi_entry().image_handle())?;
    efi_print!("Image path: {}\n", get_device_path(loaded_image.interface()?.device_handle)?);

    let mut gpt_buf = vec![0u8; Gpt::required_buffer_size(128)?];
    let mut gpt = Gpt::new_from_buffer(128, &mut gpt_buf[..])?;

    efi_print!("Scanning block devices...\n");
    let block_io_handles = bs.locate_handle_buffer_by_protocol::<BlockIoProtocol>()?;
    for (i, handle) in block_io_handles.handles().iter().enumerate() {
        efi_print!("-------------------\n");
        efi_print!("Block device #{}: {}\n", i, get_device_path(*handle)?);

        let mut blk_dev = EfiBlockDevice(bs.open_protocol::<BlockIoProtocol>(*handle)?);
        let mut scratch = vec![0u8; gbl_storage::required_scratch_size(&mut blk_dev)?];
        efi_print!(
            "block size: {}, blocks: {}, alignment: {}\n",
            blk_dev.block_size(),
            blk_dev.num_blocks(),
            blk_dev.alignment()
        );
        match blk_dev.sync_gpt(&mut gpt, &mut scratch) {
            Ok(()) => {
                efi_print!("GPT found!\n");
                for e in gpt.entries()? {
                    efi_print!("{}\n", e);
                }
            }
            Err(e) => {
                efi_print!("No GPT on device. {}\n", e);
            }
        }
    }
    Ok(())
}

#[no_mangle]
pub extern "C" fn efi_main(image_handle: *mut core::ffi::c_void, systab_ptr: *mut EfiSystemTable) {
    main(image_handle, systab_ptr).unwrap();
    efi_print!("\nStop here\n");
    loop {}
}

#[panic_handler]
fn panic(panic: &PanicInfo) -> ! {
    efi_print!("Panics! {}\n", panic);
    loop {}
}
