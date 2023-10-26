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

use alloc::vec::Vec;
use bootimg::ImageError;
use core::ffi::CStr;
use core::fmt::Write;
use core::str::from_utf8;
use efi::defs::EfiGuid;
use efi::{
    allocate_raw_memory, BlockIoProtocol, DeviceHandle, DevicePathProtocol, DevicePathText,
    DevicePathToTextProtocol, EfiEntry, EfiError, Protocol,
};
use fdt::Fdt;

use fdt::{FdtError, FdtHeader};
use gbl_storage::{required_scratch_size, BlockDevice, Gpt, StorageError};

pub const EFI_DTB_TABLE_GUID: EfiGuid =
    EfiGuid::new(0xb1b621d5, 0xf19c, 0x41a5, [0x83, 0x0b, 0xd9, 0x15, 0x2c, 0x69, 0xaa, 0xe0]);

/// Helper macro for printing message via `EFI_SIMPLE_TEXT_OUTPUT_PROTOCOL` in
/// `EFI_SYSTEM_TABLE.ConOut`.
#[macro_export]
macro_rules! efi_print {
    ( $efi_entry:expr, $( $x:expr ),* ) => {
        write!($efi_entry.system_table().con_out().unwrap(), $($x,)*).unwrap()
    };
}

/// GBL EFI application error type.
pub type Result<T> = core::result::Result<T, GblEfiError>;

/// Error type for EFI application.
#[derive(Debug)]
pub enum EfiAppError {
    ArithmeticOverflow,
    InvalidString,
    NoFdt,
    NotFound,
    OutOfMemory,
    Unsupported,
}

/// A top level error type that consolidates errors from different libraries.
#[derive(Debug)]
pub enum GblEfiError {
    BootConfigError(bootconfig::BootconfigError),
    EfiAppError(EfiAppError),
    EfiError(efi::EfiError),
    FdtError(fdt::FdtError),
    ImageError(ImageError),
    StorageError(gbl_storage::StorageError),
}

impl From<bootconfig::BootconfigError> for GblEfiError {
    fn from(error: bootconfig::BootconfigError) -> GblEfiError {
        GblEfiError::BootConfigError(error)
    }
}

impl From<EfiAppError> for GblEfiError {
    fn from(error: EfiAppError) -> GblEfiError {
        GblEfiError::EfiAppError(error)
    }
}

impl From<EfiError> for GblEfiError {
    fn from(error: EfiError) -> GblEfiError {
        GblEfiError::EfiError(error)
    }
}

impl From<FdtError> for GblEfiError {
    fn from(error: FdtError) -> GblEfiError {
        GblEfiError::FdtError(error)
    }
}

impl From<ImageError> for GblEfiError {
    fn from(error: ImageError) -> GblEfiError {
        GblEfiError::ImageError(error)
    }
}

impl From<StorageError> for GblEfiError {
    fn from(error: StorageError) -> GblEfiError {
        GblEfiError::StorageError(error)
    }
}

/// Check and convert an integer into usize
fn to_usize<T: TryInto<usize>>(val: T) -> Result<usize> {
    Ok(val.try_into().map_err(|_| EfiAppError::ArithmeticOverflow)?)
}

fn round_up<L: TryInto<usize>, R: TryInto<usize>>(lhs: L, rhs: R) -> Result<usize> {
    // (lhs + rhs - 1) / rhs * rhs
    let lhs = to_usize(lhs)?;
    let rhs = to_usize(rhs)?;
    let compute = || lhs.checked_add(rhs.checked_sub(1)?)?.checked_div(rhs)?.checked_mul(rhs);
    Ok(compute().ok_or_else(|| EfiAppError::ArithmeticOverflow)?)
}

fn add<L: TryInto<usize>, R: TryInto<usize>>(lhs: L, rhs: R) -> Result<usize> {
    Ok(to_usize(lhs)?.checked_add(to_usize(rhs)?).ok_or_else(|| EfiAppError::ArithmeticOverflow)?)
}

fn mul<L: TryInto<usize>, R: TryInto<usize>>(lhs: L, rhs: R) -> Result<usize> {
    Ok(to_usize(lhs)?.checked_mul(to_usize(rhs)?).ok_or_else(|| EfiAppError::ArithmeticOverflow)?)
}

fn aligned_subslice(bytes: &mut [u8], alignment: usize) -> Result<&mut [u8]> {
    let addr = bytes.as_ptr() as usize;
    Ok(&mut bytes[round_up(addr, alignment)? - addr..])
}

// Implement a block device on top of BlockIoProtocol
pub struct EfiBlockDevice<'a>(pub Protocol<'a, BlockIoProtocol>);

impl BlockDevice for EfiBlockDevice<'_> {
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
        self.0.read_blocks(blk_offset, out).is_ok()
    }

    fn write_blocks(&mut self, blk_offset: u64, data: &[u8]) -> bool {
        self.0.write_blocks(blk_offset, data).is_ok()
    }
}

/// A GPT block device type.
/// It wraps `BlockDevice` APIs with internally maintained scratch and GPT buffers to simplify
/// usage
pub struct EfiGptDevice<'a> {
    blk_dev: EfiBlockDevice<'a>,
    scratch: Vec<u8>,
    gpt_buffer: Vec<u8>,
}

impl<'a> EfiGptDevice<'a> {
    /// Initilaize from a `BlockIoProtocol` EFI protocol
    pub fn new(protocol: Protocol<'a, BlockIoProtocol>) -> Result<Self> {
        let mut blk_dev = EfiBlockDevice(protocol);
        let scratch = vec![0u8; required_scratch_size(&mut blk_dev)?];
        let mut gpt_buffer = vec![0u8; Gpt::required_buffer_size(128)?];
        Gpt::new_from_buffer(128, &mut gpt_buffer)?;
        Ok(Self { blk_dev, scratch, gpt_buffer })
    }

    /// Returns the raw `BlockDevice` trait.
    pub fn block_device(&mut self) -> &mut (impl 'a + BlockDevice) {
        &mut self.blk_dev
    }

    /// Wrapper of BlockDevice::sync_gpt()
    pub fn sync_gpt(&mut self) -> Result<()> {
        // SAFETY: GPT buffer is initialized in new().
        let mut gpt = unsafe { Gpt::get_from_buffer(&mut self.gpt_buffer[..])? };
        self.blk_dev.sync_gpt(&mut gpt, &mut self.scratch[..])?;
        Ok(())
    }

    /// Returns the GPT.
    pub fn gpt<'b>(&'b mut self) -> Result<Gpt<'b>> {
        // SAFETY: GPT buffer is initialized in new().
        Ok(unsafe { Gpt::get_from_buffer(&mut self.gpt_buffer[..])? })
    }

    /// Wrapper of BlockDevice::read_gpt_partition()
    pub fn read_gpt_partition(
        &mut self,
        part_name: &str,
        offset: u64,
        out: &mut [u8],
    ) -> Result<()> {
        // SAFETY: GPT buffer is initialized in new().
        let mut gpt = unsafe { Gpt::get_from_buffer(&mut self.gpt_buffer[..])? };
        Ok(self.blk_dev.read_gpt_partition(
            &mut gpt,
            part_name,
            offset,
            out,
            &mut self.scratch[..],
        )?)
    }
}

/// A object that searches and read/write from multiple GPT devices.
/// Platforms like cuttlefish may have additional block devices for storing device specific data
/// such as bootconfig.
pub struct MultiGptDevices<'a> {
    gpt_devices: Vec<EfiGptDevice<'a>>,
}

impl<'a> MultiGptDevices<'a> {
    pub fn new(gpt_devices: Vec<EfiGptDevice<'a>>) -> Self {
        Self { gpt_devices }
    }

    /// Traverse all gpt devices and return the size of the target partition on the first match.
    pub fn partition_size(&mut self, part: &str) -> Result<Option<usize>> {
        for device in &mut self.gpt_devices[..] {
            match device.gpt()?.find_partition(part)? {
                Some(p) => {
                    return Ok(Some(mul(p.blocks()?, device.block_device().block_size())?));
                }
                _ => {}
            }
        }
        Ok(None)
    }

    /// Traverse all gpt devices and read the given partition on the first match.
    pub fn read_gpt_partition(
        &mut self,
        part_name: &str,
        offset: u64,
        out: &mut [u8],
    ) -> Result<()> {
        for device in &mut self.gpt_devices[..] {
            match device.gpt()?.find_partition(part_name)? {
                Some(_) => {
                    return Ok(device.read_gpt_partition(part_name, offset, out)?);
                }
                _ => {}
            }
        }
        Err(EfiAppError::NotFound.into())
    }
}

/// Helper function to get the `DevicePathText` from a `DeviceHandle`.
pub fn get_device_path<'a>(
    entry: &'a EfiEntry,
    handle: DeviceHandle,
) -> Result<DevicePathText<'a>> {
    let bs = entry.system_table().boot_services();
    let path = bs.open_protocol::<DevicePathProtocol>(handle)?;
    let path_to_text = bs.find_first_and_open::<DevicePathToTextProtocol>()?;
    Ok(path_to_text.convert_device_path_to_text(&path, false, false)?)
}

/// Find FDT from EFI configuration table.
pub fn get_efi_fdt<'a>(entry: &'a EfiEntry) -> Option<(&FdtHeader, &[u8])> {
    if let Some(config_tables) = entry.system_table().configuration_table() {
        for table in config_tables {
            if table.vendor_guid == EFI_DTB_TABLE_GUID {
                // SAFETY: Buffer provided by EFI configuration table.
                return unsafe { FdtHeader::from_raw(table.vendor_table as *const _).ok() };
            }
        }
    }
    None
}

// Linux kernel boot address needs to be 2MB/4MB alignment depending on pagetable levels.
// Always use 4MB boot address alignment to be safe.
const KERNEL_ALIGNMENT: usize = 4 * 1024 * 1024;

/// A minimal implementation for booting Android (A slot) from disk. No ABR or AVB is performed.
/// Assume V3/V4 image with generic ramdisk in "init_boot_a" partition.
pub fn boot_android_simple(efi_entry: &EfiEntry, gpt_devices: &mut MultiGptDevices) -> Result<()> {
    // Parse boot header
    let page_size = 4096usize; // V3/V4 image has fixed page size 4096;
    let mut boot_header_buffer = vec![0u8; page_size];
    gpt_devices.read_gpt_partition("boot_a", 0, &mut boot_header_buffer[..])?;
    let boot_header = bootimg::BootImage::parse(&boot_header_buffer[..])?;
    let (kernel_size, cmdline) = match boot_header {
        bootimg::BootImage::V3(ref hdr) => (hdr.kernel_size as usize, &hdr.cmdline[..]),
        bootimg::BootImage::V4(ref hdr) => (hdr._base.kernel_size as usize, &hdr._base.cmdline[..]),
        _ => {
            efi_print!(efi_entry, "V0/V1/V2 images are not supported\n");
            return Err(GblEfiError::EfiAppError(EfiAppError::Unsupported));
        }
    };
    efi_print!(efi_entry, "boot image size: {}\n", kernel_size);
    efi_print!(efi_entry, "boot image cmdline: \"{}\"\n", from_utf8(cmdline).unwrap());

    // Parse vendor boot header.
    let mut vendor_boot_header_buffer = vec![0u8; page_size];
    gpt_devices.read_gpt_partition("vendor_boot_a", 0, &mut vendor_boot_header_buffer[..])?;
    let vendor_boot_header = bootimg::VendorImageHeader::parse(&vendor_boot_header_buffer[..])?;
    let (vendor_ramdisk_size, vendor_hdr_size, vendor_cmdline) = match vendor_boot_header {
        bootimg::VendorImageHeader::V3(ref hdr) => (
            hdr.vendor_ramdisk_size as usize,
            round_up(hdr.bytes().len(), hdr.page_size)?,
            &hdr.cmdline[..],
        ),
        bootimg::VendorImageHeader::V4(ref hdr) => (
            hdr._base.vendor_ramdisk_size as usize,
            round_up(hdr.bytes().len(), hdr._base.page_size)?,
            &hdr._base.cmdline[..],
        ),
    };
    efi_print!(efi_entry, "vendor ramdisk size: {}\n", vendor_ramdisk_size);
    efi_print!(efi_entry, "vendor cmdline: \"{}\"\n", from_utf8(vendor_cmdline).unwrap());

    // Parse init_boot header
    let mut init_boot_header_buffer = vec![0u8; page_size];
    gpt_devices.read_gpt_partition("init_boot_a", 0, &mut init_boot_header_buffer[..])?;
    let init_boot_header = bootimg::BootImage::parse(&init_boot_header_buffer[..])?;
    let generic_ramdisk_size = match init_boot_header {
        bootimg::BootImage::V3(ref hdr) => hdr.ramdisk_size as usize,
        bootimg::BootImage::V4(ref hdr) => hdr._base.ramdisk_size as usize,
        _ => {
            efi_print!(efi_entry, "V0/V1/V2 images are not supported\n");
            return Err(GblEfiError::EfiAppError(EfiAppError::Unsupported));
        }
    };
    efi_print!(efi_entry, "init_boot image size: {}\n", generic_ramdisk_size);

    // Load and prepare various images.

    // SAFETY: Initial state doesn't matter
    let mut raw_memory =
        unsafe { allocate_raw_memory(&efi_entry, 128 * 1024 * 1024 + 2 * KERNEL_ALIGNMENT) }
            .ok_or_else(|| GblEfiError::EfiAppError(EfiAppError::OutOfMemory))?;

    let load = aligned_subslice(&mut raw_memory[..], KERNEL_ALIGNMENT)?;

    // Load kernel
    gpt_devices.read_gpt_partition("boot_a", page_size as u64, &mut load[..kernel_size])?;
    let mut curr = round_up(kernel_size, KERNEL_ALIGNMENT)?;

    // Load vendor ramdisk
    let ramdisk_addr = load[curr..].as_ptr() as u64;
    gpt_devices.read_gpt_partition(
        "vendor_boot_a",
        vendor_hdr_size as u64,
        &mut load[curr..][..vendor_ramdisk_size],
    )?;
    curr = add(curr, vendor_ramdisk_size)?;

    // Load generic ramdisk
    gpt_devices.read_gpt_partition(
        "init_boot_a",
        page_size as u64,
        &mut load[curr..][..generic_ramdisk_size],
    )?;
    curr = add(curr, generic_ramdisk_size)?;

    // Use the remaining buffer for bootconfig
    let mut bootconfig_builder = bootconfig::BootConfigBuilder::new(&mut load[curr..])?;
    // Add slot index
    bootconfig_builder.add("androidboot.slot_suffix=_a\n")?;
    // By default, boot mode is recovery. The following needs to be added to do normal boot.
    // However, normal boot requires additional bootconfig generated during AVB, which has not been
    // implemented yet.
    //
    // bootconfig_builder.add("androidboot.force_normal_boot=1\n")?;

    // V4 image has vendor bootconfig.
    match vendor_boot_header {
        bootimg::VendorImageHeader::V4(ref hdr) => {
            let mut off: usize = add(
                vendor_hdr_size,
                round_up(hdr._base.vendor_ramdisk_size, hdr._base.page_size)?,
            )?;
            off = add(off, round_up(hdr._base.dtb_size, hdr._base.page_size)?)?;
            off = add(off, round_up(hdr.vendor_ramdisk_table_size, hdr._base.page_size)?)?;
            bootconfig_builder.add_with(|out| {
                gpt_devices
                    .read_gpt_partition(
                        "vendor_boot_a",
                        off as u64,
                        &mut out[..hdr.bootconfig_size as usize],
                    )
                    .ok()?;
                Some(hdr.bootconfig_size as usize)
            })?;
        }
        _ => {}
    }
    // Check if there is a device specific bootconfig partition.
    match gpt_devices.partition_size("bootconfig")? {
        Some(sz) => {
            bootconfig_builder.add_with(|out| {
                let max_size = core::cmp::min(sz, out.len());
                gpt_devices.read_gpt_partition("bootconfig", 0, &mut out[..max_size]).ok()?;
                // Compute the actual config string size.
                Some(CStr::from_bytes_until_nul(&out[..]).ok()?.to_bytes().len())
            })?;
        }
        _ => {}
    }
    efi_print!(efi_entry, "final bootconfig: \"{}\"\n", bootconfig_builder);
    curr = add(curr, bootconfig_builder.config_bytes().len())?;
    let ramdisk_end = load[curr..].as_ptr() as u64;

    // Prepare FDT.

    // For cuttlefish, FDT comes from EFI vendor configuration table installed by u-boot. In real
    // product, it may come from vendor boot image.
    let (_, fdt_bytes) = get_efi_fdt(&efi_entry).ok_or_else(|| EfiAppError::NoFdt)?;
    let fdt_origin = Fdt::new(fdt_bytes)?;

    // Use the remaining load buffer for updating FDT.
    let (laoded_images, mut fdt_buf) = load.split_at_mut(curr);
    let fdt_buf = aligned_subslice(&mut fdt_buf, 8)?;
    let mut fdt = Fdt::new_from_init(&mut fdt_buf[..], fdt_bytes)?;

    // Add ramdisk range to FDT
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
    efi_print!(&efi_entry, "linux,initrd-start: {:#x}\n", ramdisk_addr);
    efi_print!(&efi_entry, "linux,initrd-end: {:#x}\n", ramdisk_end);

    // Concantenate and add kernel commandline to FDT.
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
    efi_print!(&efi_entry, "final cmdline: \"{}\"\n", from_utf8(cmdline_payload).unwrap());

    // Finalize FDT to actual used size.
    fdt.shrink_to_fit()?;

    efi_print!(
        &efi_entry,
        "\nBooting kernel @ {:#x}, fdt @ {:#x}\n\n",
        laoded_images.as_ptr() as usize,
        fdt_buf.as_ptr() as usize
    );

    #[cfg(target_arch = "aarch64")]
    {
        boot::arch::aarch64::jump_linux_el2_or_lower(laoded_images, fdt_buf);
    }

    efi_print!("Boot returns or not implemented\n");

    Ok(())
}

/// A helper to convert a bytes slice containing a null-terminated string to `str`
fn cstr_bytes_to_str(data: &[u8]) -> Result<&str> {
    Ok(CStr::from_bytes_until_nul(data)
        .map_err(|_| EfiAppError::InvalidString)?
        .to_str()
        .map_err(|_| EfiAppError::InvalidString)?)
}
