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

//! This EFI application implements a demo for booting Android/Fuchsia from disk. See
//! bootable/libbootloader/gbl/README.md for how to run the demo. See comments of
//! `android_boot:android_boot_demo()` and `fuchsia_boot:fuchsia_boot_demo()` for
//! supported/unsupported features at the moment.

#![no_std]
#![no_main]

#[cfg(target_arch = "riscv64")]
mod riscv64;

use core::ffi::c_void;
use efi_application::initialize;
use efi_types::EfiSystemTable;
use gbl_efi::app_main;

/// EFI application entry point. Does not return.
#[no_mangle]
pub extern "C" fn efi_main(image_handle: *mut c_void, systab_ptr: *mut EfiSystemTable) {
    // SAFETY:
    // * `image_handle` and `systab_ptr` are valid as they are provided by UEFI firmware
    // * we do not retain `image_handle` or `systab_ptr`
    app_main(unsafe { initialize(image_handle, systab_ptr) }).unwrap();
    loop {}
}
