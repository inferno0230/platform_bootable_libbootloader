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

use alloc::vec::Vec;
use bootimg::defs::boot_img_hdr_v3;
use core::fmt::Write;
use core::mem::size_of;
use gbl_storage::{required_scratch_size, BlockDevice, Gpt, StorageError};

use efi::defs::{EfiGuid, EfiSystemTable};
use efi::{
    allcoate_raw_memory, initialize, BlockIoProtocol, DeviceHandle, DevicePathProtocol,
    DevicePathText, DevicePathToTextProtocol, EfiEntry, EfiError, LoadedImageProtocol, Protocol,
};

#[macro_use]
mod lib;
use lib::{boot_as_android, get_device_path, EfiGptDevice, Result, EFI_DTB_TABLE_GUID};

// For the `vec!` macro
#[macro_use]
extern crate alloc;

fn main(image_handle: *mut core::ffi::c_void, systab_ptr: *mut EfiSystemTable) -> Result<()> {
    let entry = initialize(image_handle, systab_ptr);

    efi_print!(entry, "\n\n****Rust EFI Application****\n\n");

    let bs = entry.system_table().boot_services();
    let loaded_image = bs.open_protocol::<LoadedImageProtocol>(entry.image_handle())?;
    efi_print!(entry, "Image path: {}\n", get_device_path(&entry, loaded_image.device_handle()?)?);

    let mut gpt_buf = vec![0u8; Gpt::required_buffer_size(128)?];
    let mut gpt = Gpt::new_from_buffer(128, &mut gpt_buf[..])?;

    efi_print!(entry, "Scanning block devices...\n");
    let block_dev_handles = bs.locate_handle_buffer_by_protocol::<BlockIoProtocol>()?;
    for (i, handle) in block_dev_handles.handles().iter().enumerate() {
        efi_print!(entry, "-------------------\n");
        efi_print!(entry, "Block device #{}: {}\n", i, get_device_path(&entry, *handle)?);

        let mut buffer = Vec::<u8>::new();
        let mut gpt_dev =
            EfiGptDevice::new(bs.open_protocol::<BlockIoProtocol>(*handle)?, &mut buffer)?;
        efi_print!(
            entry,
            "block size: {}, blocks: {}, alignment: {}\n",
            gpt_dev.block_device().block_size(),
            gpt_dev.block_device().num_blocks(),
            gpt_dev.block_device().alignment()
        );
        match gpt_dev.sync_gpt() {
            Ok(()) => {
                efi_print!(entry, "GPT found!\n");
                for e in gpt_dev.gpt().entries()? {
                    efi_print!(entry, "{}\n", e);
                }
                match boot_as_android(&entry, &mut gpt_dev) {
                    Err(e) => {
                        efi_print!(entry, "boot_as_android failed. {:?}\n", e);
                    }
                    _ => {}
                }
            }
            Err(e) => {
                efi_print!(entry, "No GPT on device. {:?}\n", e);
            }
        };
    }
    {
        let mut kernel_buffer = allcoate_raw_memory(&entry, 64 * 1024 * 1024).unwrap();
        efi_print!(entry, "Allocated a large kernel buffer: {}\n", kernel_buffer.buffer.len());
    }
    #[cfg(target_arch = "aarch64")]
    {
        efi_print!(entry, "aarch64 current EL: {:?}\n", boot::arch::aarch64::current_el());
    }

    Ok(())
}

fn load_android_image(
    efi_entry: &EfiEntry,
    gpt_dev: &mut EfiGptDevice,
    buffer: &mut [u8],
) -> Result<()> {
    gpt_dev.read_gpt_partition("boot_a", 0, &mut buffer[..size_of::<boot_img_hdr_v3>()])
}

#[no_mangle]
pub extern "C" fn efi_main(image_handle: *mut core::ffi::c_void, systab_ptr: *mut EfiSystemTable) {
    main(image_handle, systab_ptr).unwrap();
    loop {}
}

#[no_mangle]
pub extern "C" fn __chkstk() {}
