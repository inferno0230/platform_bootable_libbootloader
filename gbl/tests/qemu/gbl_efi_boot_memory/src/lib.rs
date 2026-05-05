// Copyright 2026, The Android Open Source Project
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

//! Implementation of the `GblEfiBootMemoryProtocol` for qemu tests.

#![cfg_attr(not(test), no_std)]

extern crate alloc;
use alloc::boxed::Box;
use core::sync::atomic::{AtomicUsize, Ordering};
use efi::protocol::gbl_efi_boot_memory::GblBootMemoryProtocol;
use efi_types::{
    defs::{
        EfiStatus, GblEfiBootBufferType, GblEfiBootMemoryProtocol,
        GBL_EFI_BOOT_BUFFER_TYPE_GENERAL_LOAD, GBL_EFI_BOOT_MEMORY_PROTOCOL_REVISION,
    },
    EfiHandle, EFI_STATUS_INVALID_PARAMETER,
};
use liberror::{result_to_efi_status, Error, Result};

static PROTOCOL_HANDLE: AtomicUsize = AtomicUsize::new(0);

/// Implementation of `get_boot_buffer`.
///
/// # Safety
///
/// Caller must guarantee that `size` and `addr` are valid pointers.
pub unsafe extern "efiapi" fn get_boot_buffer(
    protocol: *mut GblEfiBootMemoryProtocol,
    buf_type: GblEfiBootBufferType,
    size: *mut usize,
    addr: *mut *mut core::ffi::c_void,
) -> EfiStatus {
    // We only support one instance of this protocol.
    if protocol as usize != PROTOCOL_HANDLE.load(Ordering::SeqCst) {
        return EFI_STATUS_INVALID_PARAMETER;
    }

    result_to_efi_status((|| {
        // SAFETY: By safety requirement, `size` and `addr` are valid pointers.
        let (size, addr) = unsafe { size.as_mut().zip(addr.as_mut()).ok_or(Error::InvalidInput)? };
        match buf_type {
            GBL_EFI_BOOT_BUFFER_TYPE_GENERAL_LOAD => {
                // GBL by default allocates 256mb of general load buffer, which is too much for
                // test. Instruct GBL to use smaller size using this protocol.
                // TODO(b/499359597): Make the size configurable.
                *size = 16 * 1024 * 1024;
                *addr = core::ptr::null_mut();
            }
            _ => return Err(Error::NotFound),
        }
        Ok(())
    })())
}

/// Installs the `GblEfiBootMemoryProtocol` instance into the EFI system table.
pub fn install(efi_entry: &efi::EfiEntry) -> Result<()> {
    let bs = efi_entry.system_table().boot_services();
    let mut handle: EfiHandle = core::ptr::null_mut();
    let interface = Box::leak(Box::new(GblEfiBootMemoryProtocol {
        revision: GBL_EFI_BOOT_MEMORY_PROTOCOL_REVISION,
        get_partition_buffer: None,
        sync_partition_buffer: None,
        get_boot_buffer: Some(get_boot_buffer),
    }));
    PROTOCOL_HANDLE.store(interface as *const _ as usize, Ordering::SeqCst);
    bs.install_protocol_interface::<GblBootMemoryProtocol>(&mut handle, interface)?;
    Ok(())
}
