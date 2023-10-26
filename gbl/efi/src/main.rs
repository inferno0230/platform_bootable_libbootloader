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
use core::fmt::Write;
use gbl_storage::BlockDevice;

use efi::defs::EfiSystemTable;
use efi::{initialize, BlockIoProtocol, LoadedImageProtocol};

// For the `vec!` macro
#[macro_use]
extern crate alloc;

#[macro_use]
mod utils;
use utils::{boot_android_simple, get_device_path, EfiGptDevice, MultiGptDevices, Result};

fn main(image_handle: *mut core::ffi::c_void, systab_ptr: *mut EfiSystemTable) -> Result<()> {
    let entry = initialize(image_handle, systab_ptr);

    efi_print!(entry, "\n\n****Rust EFI Application****\n\n");

    let bs = entry.system_table().boot_services();
    let loaded_image = bs.open_protocol::<LoadedImageProtocol>(entry.image_handle())?;
    efi_print!(entry, "Image path: {}\n", get_device_path(&entry, loaded_image.device_handle()?)?);

    efi_print!(entry, "Scanning block devices...\n");
    let block_dev_handles = bs.locate_handle_buffer_by_protocol::<BlockIoProtocol>()?;
    let mut gpt_devices = Vec::<EfiGptDevice>::new();
    for (i, handle) in block_dev_handles.handles().iter().enumerate() {
        efi_print!(entry, "-------------------\n");
        efi_print!(entry, "Block device #{}: {}\n", i, get_device_path(&entry, *handle)?);
        let mut gpt_dev = EfiGptDevice::new(bs.open_protocol::<BlockIoProtocol>(*handle)?)?;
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
                for e in gpt_dev.gpt()?.entries()? {
                    efi_print!(entry, "{}\n", e);
                }
                gpt_devices.push(gpt_dev);
            }
            Err(err) => {
                efi_print!(entry, "No GPT on device. {:?}\n", err);
            }
        };
    }
    let mut multi_gpt_dev = MultiGptDevices::new(gpt_devices);
    boot_android_simple(&entry, &mut multi_gpt_dev)?;
    Ok(())
}

#[no_mangle]
pub extern "C" fn efi_main(image_handle: *mut core::ffi::c_void, systab_ptr: *mut EfiSystemTable) {
    main(image_handle, systab_ptr).unwrap();
    loop {}
}

#[no_mangle]
pub extern "C" fn __chkstk() {}
