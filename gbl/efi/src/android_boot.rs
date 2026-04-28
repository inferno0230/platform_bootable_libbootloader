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

use crate::{fastboot::efi_gbl_fastboot_entry, ops::Ops};
use efi::{efi_println, exit_boot_services, EfiEntry};
use libgbl::{
    android_boot::{android_main, BootBuffer},
    gbl_println, GblOps, Result,
};

/// Android bootloader main entry (before booting).
///
/// On success, returns a tuple of slices (ramdisk, fdt, kernel, remains).
pub fn efi_android_load<'a>(
    ops: &mut Ops,
    load: BootBuffer<'a>,
) -> Result<(&'a [u8], &'a [u8], &'a [u8], &'a mut [u8])> {
    let entry = ops.efi_entry;
    gbl_println!(ops, "Try booting as Android");
    Ok(android_main(ops, load, |fb| efi_gbl_fastboot_entry(entry, fb))?)
}

/// Exits boot services and boots loaded android images.
#[allow(unused_variables)]
pub fn efi_android_boot(
    entry: EfiEntry,
    kernel: &[u8],
    ramdisk: &[u8],
    fdt: &[u8],
    remains: &mut [u8],
) -> Result<()> {
    efi_println!(entry, "");
    efi_println!(
        entry,
        "Booting kernel @ {:#x}, ramdisk @ {:#x}, fdt @ {:#x}",
        kernel.as_ptr() as usize,
        ramdisk.as_ptr() as usize,
        fdt.as_ptr() as usize
    );

    #[cfg(target_arch = "aarch64")]
    {
        // TODO(b/473552136): Temporary test for tracing functionality.
        #[cfg(feature = "gbl_tracing")]
        {
            unsafe extern "C" {
                safe fn get_peak_stack() -> usize;
            }
            efi_println!(entry, "max stack used: {} bytes", get_peak_stack());
        }
        let _ = exit_boot_services(entry, remains)?;
        // SAFETY: We currently targets at Cuttlefish emulator where images are provided valid.
        unsafe { boot::aarch64::jump_linux_el2_or_lower(kernel, ramdisk, fdt) };
    }

    #[cfg(any(target_arch = "x86_64"))]
    {
        use efi_types::{
            EFI_ALLOCATOR_TYPE_ALLOCATE_ADDRESS, EFI_ALLOCATOR_TYPE_ALLOCATE_ANY_PAGES,
            EFI_MEMORY_TYPE_LOADER_CODE, EFI_MEMORY_TYPE_LOADER_DATA,
        };
        use fdt::Fdt;
        use liberror::Error;
        use libgbl::android_boot::device_tree::PROP_BOOTARGS;

        let fdt = Fdt::new(&fdt[..])?;
        // SAFETY: We currently target at Cuttlefish emulator where images are provided valid.
        unsafe {
            boot::x86::boot_linux_bzimage(
                kernel,
                ramdisk,
                fdt.get_property("chosen", PROP_BOOTARGS).unwrap(),
                |e820_entries, efi_info| {
                    let pages_needed = 16;
                    let mmap_ptr = entry.system_table()
                                        .boot_services()
                                        .allocate_pages(EFI_ALLOCATOR_TYPE_ALLOCATE_ANY_PAGES,
                                                        EFI_MEMORY_TYPE_LOADER_DATA, 0, pages_needed)?;
                    let mmap_buffer =
                               core::slice::from_raw_parts_mut(mmap_ptr as *mut u8, pages_needed * 4096);

                    // "EL64" Signature tells the kernel it's a 64-bit EFI boot
                    efi_info.efi_loader_signature = 0x34364c45;
                    // Pass the physical address of the UEFI System Table
                    let systab_addr = entry.system_table().as_ptr() as u64;
                    efi_info.efi_systab = (systab_addr & 0xFFFFFFFF) as u32;
                    efi_info.efi_systab_hi = (systab_addr >> 32) as u32;

                    // Get the memory map.
                    let efi_mmap = exit_boot_services(entry, mmap_buffer)?;

                    // Pass the Memory Map pointers and metadata
                    efi_info.efi_memdesc_version = efi_mmap.descriptor_version() as u32;
                    efi_info.efi_memdesc_size = efi_mmap.descriptor_size() as u32;
                    efi_info.efi_memmap_size = efi_mmap.buffer().len() as u32;
                    efi_info.efi_memmap = (mmap_ptr as u64 & 0xFFFFFFFF) as u32;
                    efi_info.efi_memmap_hi = (mmap_ptr as u64 >> 32) as u32;

                    let mut idx = 0;
                    for (_i, mem) in efi_mmap.into_iter().enumerate() {
                        let cur_type = crate::utils::efi_to_e820_mem_type(mem.memory_type);
                        // Coalesce adjacent memory regions of similar type
                        if idx != 0
                            && (e820_entries[idx - 1].type_ == cur_type)
                            && ((e820_entries[idx - 1].addr + e820_entries[idx - 1].size)
                                == mem.physical_start) {
                            e820_entries[idx - 1].size += mem.number_of_pages * 4096;
                        } else {
                            if idx >= e820_entries.len() {
                                return Err(Error::MemoryMapCallbackError(-1));
                            }

                            e820_entries[idx] = boot::x86::e820entry {
                                addr: mem.physical_start,
                                size: mem.number_of_pages * 4096,
                                type_: crate::utils::efi_to_e820_mem_type(mem.memory_type),
                            };
                            idx += 1;
                        }
                    }

                    // Sort the memory map entries by address as required by linux boot protocol.
                    e820_entries[0..idx].sort_unstable_by_key(|e820_entry| e820_entry.addr);

                    Ok(idx.try_into().unwrap())
                },
                |addr, pages_needed, is_code| {
                    let boot_services = entry.system_table().boot_services();
                    let mem_type = if is_code {
                        EFI_MEMORY_TYPE_LOADER_CODE
                    } else {
                        EFI_MEMORY_TYPE_LOADER_DATA
                    };
                    let alloc_type = if addr != 0 {
                        EFI_ALLOCATOR_TYPE_ALLOCATE_ADDRESS
                    } else {
                        EFI_ALLOCATOR_TYPE_ALLOCATE_ANY_PAGES
                    };
                    let ptr =
                        boot_services.allocate_pages(alloc_type, mem_type, addr, pages_needed)?;
                    Ok(ptr as _)
                },
                0x9_0000,
            )?;
        }
        unreachable!();
    }

    #[cfg(target_arch = "riscv64")]
    {
        let boot_hart_id = entry
            .system_table()
            .boot_services()
            .find_first_and_open::<efi::protocol::riscv::RiscvBootProtocol>()?
            .get_boot_hartid()?;
        efi_println!(entry, "riscv boot_hart_id: {}", boot_hart_id);
        let _ = exit_boot_services(entry, remains)?;
        // SAFETY: We currently target at Cuttlefish emulator where images are provided valid.
        unsafe { boot::riscv64::jump_linux(kernel, boot_hart_id, fdt) };
    }
}
