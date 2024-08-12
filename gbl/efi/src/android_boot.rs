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

use core::ffi::CStr;
use core::fmt::Write;
use core::str::from_utf8;

use bootconfig::BootConfigBuilder;
use bootimg::VendorImageHeader;
use efi::{
    efi_print, efi_println, exit_boot_services, protocol::image_loading::ImageBuffer, EfiEntry,
};
use fdt::Fdt;
use liberror::Error;
use libgbl::{IntegrationError, Result};
use misc::{AndroidBootMode, BootloaderMessage};
use safemath::SafeNum;
use zerocopy::ByteSlice;

use crate::{
    efi_blocks::{find_block_devices, EfiMultiBlockDevices},
    utils::{cstr_bytes_to_str, get_efi_fdt},
};

use crate::avb::{GblEfiAvbOps, PAGE_SIZE};
use avb::{slot_verify, HashtreeErrorMode, Ops, SlotVerifyFlags};

// Linux kernel requires 2MB alignment.
const KERNEL_ALIGNMENT: usize = 2 * 1024 * 1024;
// libfdt requires FDT buffer to be 8-byte aligned.
const FDT_ALIGNMENT: usize = 8;

/// A helper macro for creating a null-terminated string literal as CStr.
macro_rules! cstr_literal {
    ( $( $x:expr ),* $(,)?) => {
       CStr::from_bytes_until_nul(core::concat!($($x),*, "\0").as_bytes()).unwrap()
    };
}

/// Helper function for performing libavb verification.
fn avb_verify_slot<'a, 'b, 'c>(
    gpt_dev: &'b mut EfiMultiBlockDevices,
    kernel: &'b [u8],
    vendor_boot: &'b [u8],
    init_boot: &'b [u8],
    bootconfig_builder: &'b mut BootConfigBuilder<'c>,
) -> Result<()> {
    let preloaded = [("boot", kernel), ("vendor_boot", vendor_boot), ("init_boot", init_boot)];
    let mut avb_ops = GblEfiAvbOps::new(gpt_dev, Some(&preloaded));
    let avb_state = match avb_ops.read_is_device_unlocked()? {
        true => "orange",
        _ => "green",
    };

    let res = slot_verify(
        &mut avb_ops,
        &[cstr_literal!("boot"), cstr_literal!("vendor_boot"), cstr_literal!("init_boot")],
        Some(cstr_literal!("_a")),
        SlotVerifyFlags::AVB_SLOT_VERIFY_FLAGS_NONE,
        // For demo, we use the same setting as Cuttlefish u-boot.
        HashtreeErrorMode::AVB_HASHTREE_ERROR_MODE_RESTART_AND_INVALIDATE,
    )
    .map_err(|e| IntegrationError::from(e.without_verify_data()))?;

    // Append avb generated bootconfig.
    for cmdline_arg in res.cmdline().to_str().unwrap().split(' ') {
        write!(bootconfig_builder, "{}\n", cmdline_arg).or(Err(Error::BufferTooSmall(None)))?;
    }

    // Append "androidboot.verifiedbootstate="
    write!(bootconfig_builder, "androidboot.verifiedbootstate={}\n", avb_state)
        .or(Err(Error::BufferTooSmall(None)))?;
    Ok(())
}

/// Loads Android images from disk and fixes up bootconfig, commandline, and FDT.
///
/// A number of simplifications are made:
///
///   * No A/B slot switching is performed. It always boot from *_a slot.
///   * No dynamic partitions.
///   * Only support V3/V4 image and Android 13+ (generic ramdisk from the "init_boot" partition)
///   * Only support booting recovery from boot image
///
/// # Returns
///
/// Returns a tuple of 3 ImageBuffers corresponding to:
///   (ramdisk, FDT, kernel).
pub fn load_android_simple<'a, 'b, 'c>(
    efi_entry: &EfiEntry,
) -> Result<(ImageBuffer<'a>, ImageBuffer<'b>, ImageBuffer<'c>)> {
    let mut gpt_devices = find_block_devices(efi_entry)?;

    let mut bcb_img =
        GblEfiAvbOps::get_image_buffer(&efi_entry, "bcb", BootloaderMessage::SIZE_BYTES)?;
    gpt_devices.read_gpt_partition_sync("misc", 0, bcb_img.as_mut())?;
    let bcb = BootloaderMessage::from_bytes_ref(bcb_img.as_ref())?;
    let boot_mode = bcb.boot_mode()?;
    efi_println!(efi_entry, "boot mode from BCB: {}", boot_mode);

    // Get RamDisk image buffer
    let ramdisk_size: usize = ["init_boot_a", "vendor_boot_a"]
        .iter()
        .map(|partition| match gpt_devices.find_partition(partition).map(|v| v.size()) {
            Ok(Ok(sz)) => sz.try_into().unwrap(),
            Err(e) | Ok(Err(e)) => {
                efi_println!(efi_entry, "Error getting partition '{partition}' size: ({e})");
                0
            }
        })
        .sum();
    efi_println!(efi_entry, "Calculated ramdisk size: {ramdisk_size}");
    let ramdisk_img = GblEfiAvbOps::get_image_buffer(&efi_entry, "ramdisk", ramdisk_size)?;

    // Parse boot header.
    let mut img_hdr_buf_boot =
        GblEfiAvbOps::get_image_buffer(&efi_entry, "boot_image_header", PAGE_SIZE)?;
    let (mut kernel_img, cmdline) = GblEfiAvbOps::preload_partition(
        efi_entry,
        "boot_a",
        img_hdr_buf_boot
            .as_mut()
            .first_chunk_mut::<PAGE_SIZE>()
            .ok_or(Error::Other(Some("boot_a first chunk")))?,
        None,
    )?;
    assert_eq!(kernel_img.as_ref().as_ptr() as usize % KERNEL_ALIGNMENT, 0);
    efi_println!(efi_entry, "boot image size: {}", kernel_img.as_ref().len());
    efi_println!(efi_entry, "boot image cmdline: \"{}\"", from_utf8(cmdline).unwrap());

    // Parse vendor boot header.
    let mut img_hdr_buf_vendor_boot =
        GblEfiAvbOps::get_image_buffer(&efi_entry, "vendor_boot_image_header", PAGE_SIZE)?;
    let (mut ramdisk_img, vendor_cmdline) = GblEfiAvbOps::preload_partition(
        efi_entry,
        "vendor_boot_a",
        img_hdr_buf_vendor_boot
            .as_mut()
            .first_chunk_mut::<PAGE_SIZE>()
            .ok_or(Error::Other(Some("vendor_boot first chunk")))?,
        Some(ramdisk_img),
    )?;
    let vendor_boot_size = ramdisk_img.used().len();
    efi_println!(efi_entry, "vendor ramdisk size: {}", vendor_boot_size);
    efi_println!(efi_entry, "vendor cmdline: \"{}\"", from_utf8(vendor_cmdline).unwrap());

    // Parse init_boot header
    let mut img_hdr_buf_init_boot =
        GblEfiAvbOps::get_image_buffer(&efi_entry, "init_boot_image_header", PAGE_SIZE)?;
    let (mut ramdisk_img, _) = GblEfiAvbOps::preload_partition(
        efi_entry,
        "init_boot_a",
        img_hdr_buf_init_boot
            .as_mut()
            .first_chunk_mut::<PAGE_SIZE>()
            .ok_or(Error::Other(Some("init_boot first chunk")))?,
        Some(ramdisk_img),
    )?;
    efi_println!(
        efi_entry,
        "init_boot image size: {}",
        ramdisk_img.used().len() - vendor_boot_size
    );

    // Prepare a BootConfigBuilder to add avb generated bootconfig.
    let (boot_buf, tail) = ramdisk_img.get_split();
    let (vendor_boot_buf, init_boot_buf) = boot_buf.split_at(vendor_boot_size);
    let mut bootconfig_builder = BootConfigBuilder::new(tail)?;
    // Perform avb verification.
    avb_verify_slot(
        &mut gpt_devices,
        kernel_img.used(),
        vendor_boot_buf,
        init_boot_buf,
        &mut bootconfig_builder,
    )?;

    // Add slot index
    bootconfig_builder.add("androidboot.slot_suffix=_a\n")?;

    match boot_mode {
        // TODO(b/329716686): Support bootloader mode
        AndroidBootMode::Normal | AndroidBootMode::BootloaderBootOnce => {
            bootconfig_builder.add("androidboot.force_normal_boot=1\n")?
        }
        _ => {
            // Do nothing
        }
    }

    // V4 image has vendor bootconfig.
    {
        let mut image_header_buffer =
            GblEfiAvbOps::get_image_buffer(&efi_entry, "vendor_boot_image_header", PAGE_SIZE)?;
        gpt_devices.read_gpt_partition_sync("vendor_boot_a", 0, image_header_buffer.as_mut())?;

        let vendor_boot_header =
            VendorImageHeader::parse(image_header_buffer.as_ref()).map_err(Error::from)?;

        if let VendorImageHeader::V4(ref hdr) = vendor_boot_header {
            let bootconfig_offset =
                [hdr._base.vendor_ramdisk_size, hdr._base.dtb_size, hdr.vendor_ramdisk_table_size]
                    .into_iter()
                    .map(|image_size| SafeNum::from(image_size).round_up(hdr._base.page_size))
                    .fold(SafeNum::from(PAGE_SIZE /* vendor_hdr_size */), |acc, sz| acc + sz);

            bootconfig_builder.add_with(|out| {
                gpt_devices.read_gpt_partition_sync(
                    "vendor_boot_a",
                    bootconfig_offset.try_into()?,
                    &mut out[..hdr.bootconfig_size as usize],
                )?;
                Ok(hdr.bootconfig_size as usize)
            })?;
        }
    }
    // Check if there is a device specific bootconfig partition.
    match gpt_devices.find_partition("bootconfig").map(|v| v.size()) {
        Ok(Ok(sz)) => {
            bootconfig_builder.add_with(|out| {
                // For proof-of-concept only, we just load as much as possible and figure out the
                // actual bootconfig string length after. This however, can introduce large amount
                // of unnecessary disk access. In real implementation, we might want to either read
                // page by page or find way to know the actual length first.
                let max_size = core::cmp::min(sz.try_into().unwrap(), out.len());
                gpt_devices.read_gpt_partition_sync("bootconfig", 0, &mut out[..max_size])?;
                // Compute the actual config string size. The config is a null-terminated string.
                Ok(CStr::from_bytes_until_nul(&out[..])
                    .or(Err(Error::InvalidInput))?
                    .to_bytes()
                    .len())
            })?;
        }
        _ => {}
    }
    efi_println!(efi_entry, "final bootconfig: \"{bootconfig_builder}\"");
    let bootconfig_len = bootconfig_builder.config_bytes().len();
    efi_println!(efi_entry, "bootconfig size: \"{bootconfig_len}\"");
    ramdisk_img.add_used(bootconfig_len)?;

    // Prepare FDT.

    // For cuttlefish, FDT comes from EFI vendor configuration table installed by u-boot. In real
    // product, it may come from vendor boot image.
    let (_, fdt_bytes) = get_efi_fdt(&efi_entry).ok_or(Error::NoFdt)?;
    let fdt_origin = Fdt::new(fdt_bytes)?;

    // Use the remaining load buffer for updating FDT.
    let mut fdt_img =
        GblEfiAvbOps::get_image_buffer(&efi_entry, "fdt", fdt_bytes.len() + 128 * 1024)?;
    assert_eq!(fdt_img.as_ref().as_ptr() as usize % FDT_ALIGNMENT, 0);
    let mut fdt = Fdt::new_from_init(fdt_img.as_mut(), fdt_bytes)?;

    // Add ramdisk range to FDT
    let ramdisk_addr: u64 =
        (ramdisk_img.as_ref().as_ptr() as usize).try_into().map_err(Error::from)?;
    let ramdisk_end: u64 =
        ramdisk_addr + u64::try_from(ramdisk_img.used().len()).map_err(Error::from)?;
    fdt.set_property(
        "chosen",
        CStr::from_bytes_with_nul(b"linux,initrd-start\0").unwrap(),
        &ramdisk_addr.to_be_bytes(),
    )?;
    fdt.set_property(
        "chosen",
        CStr::from_bytes_with_nul(b"linux,initrd-end\0").unwrap(),
        &ramdisk_end.to_be_bytes(),
    )?;
    efi_println!(&efi_entry, "linux,initrd-start: {:#x}", ramdisk_addr);
    efi_println!(&efi_entry, "linux,initrd-end: {:#x}", ramdisk_end);

    // Concatenate kernel commandline and add it to FDT.
    let bootargs_prop = CStr::from_bytes_with_nul(b"bootargs\0").unwrap();
    let all_cmdline = [
        cstr_bytes_to_str(fdt_origin.get_property("chosen", bootargs_prop).unwrap_or(&[0]))?,
        " ",
        cstr_bytes_to_str(cmdline)?,
        " ",
        cstr_bytes_to_str(vendor_cmdline)?,
        "\0",
    ];
    let mut all_cmdline_len = 0;
    all_cmdline.iter().for_each(|v| all_cmdline_len += v.len());
    let cmdline_payload = fdt.set_property_placeholder("chosen", bootargs_prop, all_cmdline_len)?;
    let mut cmdline_payload_off: usize = 0;
    for ele in all_cmdline {
        cmdline_payload[cmdline_payload_off..][..ele.len()].clone_from_slice(ele.as_bytes());
        cmdline_payload_off += ele.len();
    }
    efi_println!(&efi_entry, "final cmdline: \"{}\"", from_utf8(cmdline_payload).unwrap());

    // Finalize FDT to actual used size.
    fdt.shrink_to_fit()?;
    let fdt_size = fdt.header_ref()?.actual_size();
    efi_println!(&efi_entry, "FDT size: \"{fdt_size}\"");
    fdt_img.set_used(fdt_size)?;

    Ok((ramdisk_img, fdt_img, kernel_img))
}

// The following implements a demo for booting Android from disk. It can be run from
// Cuttlefish by adding `--android_efi_loader=<path of this EFI binary>` to the command line.
//
// A number of simplifications are made (see `android_load::load_android_simple()`):
//
//   * No A/B slot switching is performed. It always boot from *_a slot.
//   * No AVB is performed.
//   * No dynamic partitions.
//   * Only support V3/V4 image and Android 13+ (generic ramdisk from the "init_boot" partition)
//
// The missing pieces above are currently under development as part of the full end-to-end boot
// flow in libgbl, which will eventually replace this demo. The demo is currently used as an
// end-to-end test for libraries developed so far.
pub fn android_boot_demo(entry: EfiEntry) -> Result<()> {
    efi_println!(entry, "Try booting as Android");

    let (mut ramdisk, mut fdt, mut kernel) = load_android_simple(&entry)?;

    efi_println!(&entry, "");
    efi_println!(
        &entry,
        "Booting kernel @ {:#x}, ramdisk @ {:#x}, fdt @ {:#x}",
        kernel.used().as_ptr() as usize,
        ramdisk.used().as_ptr() as usize,
        fdt.used().as_ptr() as usize
    );
    efi_println!(&entry, "");

    // Allocate buffer for mmap.
    let mut mmap_buffer = GblEfiAvbOps::get_image_buffer(&entry, "mmap", 64 * 1024)?;
    #[cfg(target_arch = "aarch64")]
    {
        let _ = exit_boot_services(entry, mmap_buffer.as_mut())?;
        // SAFETY: We currently targets at Cuttlefish emulator where images are provided valid.
        unsafe {
            boot::aarch64::jump_linux_el2_or_lower(kernel.used(), ramdisk.used(), fdt.used())
        };
    }

    #[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
    {
        let fdt = fdt::Fdt::new(fdt.as_ref())?;
        let efi_mmap = exit_boot_services(entry, mmap_buffer.as_mut())?;
        // SAFETY: We currently target at Cuttlefish emulator where images are provided valid.
        unsafe {
            boot::x86::boot_linux_bzimage(
                kernel.used(),
                ramdisk.used(),
                fdt.get_property(
                    "chosen",
                    core::ffi::CStr::from_bytes_with_nul(b"bootargs\0").unwrap(),
                )
                .unwrap(),
                |e820_entries| {
                    // Convert EFI memory type to e820 memory type.
                    if efi_mmap.len() > e820_entries.len() {
                        return Err(Error::MemoryMapCallbackError(-1));
                    }
                    for (idx, mem) in efi_mmap.into_iter().enumerate() {
                        e820_entries[idx] = boot::x86::e820entry {
                            addr: mem.physical_start,
                            size: mem.number_of_pages * 4096,
                            type_: crate::utils::efi_to_e820_mem_type(mem.memory_type),
                        };
                    }
                    Ok(efi_mmap.len().try_into().unwrap())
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
        let _ = exit_boot_services(entry, mmap_buffer.as_mut())?;
        // SAFETY: We currently target at Cuttlefish emulator where images are provided valid.
        unsafe { boot::riscv64::jump_linux(kernel.used(), boot_hart_id, fdt.used()) };
    }
}
