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
use core::fmt::Write;
use core::mem::{size_of, size_of_val};
use core::slice::from_raw_parts;
use core::str::from_utf8;

use bootimg::defs::boot_img_hdr_v3;
use bootimg::ImageError;
use efi::defs::{EfiGuid, EfiSystemTable};
use efi::{
    allcoate_raw_memory, initialize, BlockIoProtocol, DeviceHandle, DevicePathProtocol,
    DevicePathText, DevicePathToTextProtocol, EfiEntry, EfiError, LoadedImageProtocol, Protocol,
};
use fdt::{Fdt, FdtError, FdtHeader};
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

#[derive(Debug)]
pub enum EfiAppError {
    ArithmeticOverflow,
    InvalidInput,
    MissingFdt,
    NoMemory,
    Unsupported,
}

/// A top level error type that consolidates errors from different libraries.
#[derive(Debug)]
pub enum GblEfiError {
    StorageError(gbl_storage::StorageError),
    EfiError(efi::EfiError),
    FdtError(fdt::FdtError),
    ImageError(bootimg::ImageError),
    EfiAppError(EfiAppError),
}

impl From<StorageError> for GblEfiError {
    fn from(error: StorageError) -> GblEfiError {
        GblEfiError::StorageError(error)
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

impl From<EfiAppError> for GblEfiError {
    fn from(error: EfiAppError) -> GblEfiError {
        GblEfiError::EfiAppError(error)
    }
}

// Implement a block device on top of BlockIoProtocol
pub struct ProtocolBlockDevice<'a>(Protocol<'a, BlockIoProtocol>);

impl BlockDevice for ProtocolBlockDevice<'_> {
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

/// An object representing a GPT block device.
/// It wraps `BlockDevice` APIs called with internally held reference of scratch buffer and gpt
/// buffer created upon initialization to simplify usage.
pub struct EfiGptDevice<'a> {
    blk_dev: ProtocolBlockDevice<'a>,
    scratch: &'a mut [u8],
    gpt: Gpt<'a>,
}

impl<'a> EfiGptDevice<'a> {
    /// Initilaize from a `BlockIoProtocol` EFI protocol and a given `Vec` as scratch and GPT
    /// buffer.
    pub fn new(protocol: Protocol<'a, BlockIoProtocol>, buffer: &'a mut Vec<u8>) -> Result<Self> {
        let mut blk_dev = ProtocolBlockDevice(protocol);
        let scratch_size = required_scratch_size(&mut blk_dev)?;
        buffer.resize(scratch_size + Gpt::required_buffer_size(128)?, 0);
        let (scratch, gpt_buf) = buffer.as_mut_slice().split_at_mut(scratch_size);
        let gpt = Gpt::new_from_buffer(128, gpt_buf)?;
        Ok(Self { blk_dev, scratch, gpt })
    }

    /// Returns the raw `BlockDevice` trait.
    pub fn block_device(&mut self) -> &mut (impl 'a + BlockDevice) {
        &mut self.blk_dev
    }

    /// Wrapper of BlockDevice::sync_gpt()
    pub fn sync_gpt(&mut self) -> Result<()> {
        self.blk_dev.sync_gpt(&mut self.gpt, self.scratch)?;
        Ok(())
    }

    /// Returns the GPT.
    pub fn gpt(&mut self) -> &Gpt<'a> {
        &self.gpt
    }

    /// Wrapper of BlockDevice::read_gpt_partition()
    pub fn read_gpt_partition(
        &mut self,
        part_name: &str,
        offset: u64,
        out: &mut [u8],
    ) -> Result<()> {
        Ok(self.blk_dev.read_gpt_partition(
            &mut self.gpt,
            part_name,
            offset,
            out,
            &mut self.scratch[..],
        )?)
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
pub fn get_efi_fdt<'a>(entry: &'a EfiEntry) -> Result<Option<(&'a FdtHeader, &'a [u8])>> {
    if let Some(config_tables) = entry.system_table().configuration_table() {
        for table in config_tables {
            if table.vendor_guid == EFI_DTB_TABLE_GUID {
                let ptr = table.vendor_table as *const _;
                // SAFETY: Buffer provided by EFI configuration table.
                let header_bytes = unsafe { from_raw_parts(ptr, size_of::<FdtHeader>()) };
                let header = FdtHeader::from_bytes_ref(header_bytes)?;
                // SAFETY: Buffer provided by EFI configuration table.
                let entire = unsafe { from_raw_parts(ptr, header.actual_size()) };
                return Ok(Some((header, entire)));
            }
        }
    }
    Ok(None)
}

fn round_up<L: TryInto<usize>, R: TryInto<usize>>(lhs: L, rhs: R) -> Result<usize> {
    // (lhs + rhs - 1) / rhs * rhs
    let lhs = lhs.try_into().map_err(|_| StorageError::ArithmeticOverflow)?;
    let rhs = rhs.try_into().map_err(|_| StorageError::ArithmeticOverflow)?;
    let compute = || lhs.checked_add(rhs.checked_sub(1)?)?.checked_div(rhs)?.checked_mul(rhs);
    Ok(compute().ok_or_else(|| EfiAppError::ArithmeticOverflow)?)
}

fn add<L: TryInto<usize>, R: TryInto<usize>>(lhs: L, rhs: R) -> Result<usize> {
    let lhs = lhs.try_into().map_err(|_| StorageError::ArithmeticOverflow)?;
    let rhs = rhs.try_into().map_err(|_| StorageError::ArithmeticOverflow)?;
    Ok(lhs.checked_add(rhs).ok_or_else(|| EfiAppError::ArithmeticOverflow)?)
}

fn aligned_subslice(bytes: &mut [u8], alignment: usize) -> Result<&mut [u8]> {
    let addr = bytes.as_ptr() as usize;
    Ok(&mut bytes[round_up(addr, alignment)? - addr..])
}

fn crc32(data: &[u8]) -> u32 {
    let mut hasher = crc32fast::Hasher::new();
    hasher.update(data);
    hasher.finalize()
}

pub fn boot_as_android(efi_entry: &EfiEntry, gpt_dev: &mut EfiGptDevice) -> Result<()> {
    let raw_memory = allcoate_raw_memory(&efi_entry, 256 * 1024 * 1024)
        .ok_or_else(|| GblEfiError::EfiAppError(EfiAppError::NoMemory))?;
    let load = aligned_subslice(&mut raw_memory.buffer[..], 64 * 1024 * 1024)?;

    let mut header_buffer = vec![0u8; 4096];
    gpt_dev.read_gpt_partition("boot_a", 0, &mut header_buffer[..])?;
    let boot_image = bootimg::BootImage::parse(&header_buffer[..])?;
    let page_size = 4096usize; // V3/V4 image has fixed page size 4096;
    let (kernel_size, ramdisk_size, cmdline) = match boot_image {
        bootimg::BootImage::V3(ref hdr) => {
            (hdr.kernel_size as usize, hdr.ramdisk_size as usize, &hdr.cmdline[..])
        }
        bootimg::BootImage::V4(ref hdr) => (
            hdr._base.kernel_size as usize,
            hdr._base.ramdisk_size as usize,
            &hdr._base.cmdline[..],
        ),
        _ => {
            efi_print!(efi_entry, "V0/V1/V2 images are not supported\n");
            return Err(GblEfiError::EfiAppError(EfiAppError::Unsupported));
        }
    };

    let mut vendor_header_buffer = vec![0u8; 4096];
    gpt_dev.read_gpt_partition("vendor_boot_a", 0, &mut vendor_header_buffer[..])?;
    let vendor_boot_image = bootimg::VendorImageHeader::parse(&vendor_header_buffer[..])?;
    let (vendor_ramdisk_size, vendor_hdr_size, vendor_cmdline) = match vendor_boot_image {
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

    // Load kernel
    let mut curr: usize = 0;
    gpt_dev.read_gpt_partition("boot_a", page_size as u64, &mut load[curr..][..kernel_size])?;
    curr = round_up(add(curr, kernel_size)?, 64 * 1024 * 1024)?;

    // Load vendor ramdisk
    let ramdisk_addr = load[curr..].as_ptr() as u64;
    gpt_dev.read_gpt_partition(
        "vendor_boot_a",
        vendor_hdr_size as u64,
        &mut load[curr..][..vendor_ramdisk_size],
    )?;
    curr = add(curr, vendor_ramdisk_size)?;

    // Load generic ramdisk
    let mut init_boot_header_buffer = vec![0u8; 4096];
    gpt_dev.read_gpt_partition("init_boot_a", 0, &mut init_boot_header_buffer[..])?;
    let init_boot_image = bootimg::BootImage::parse(&init_boot_header_buffer[..])?;
    let ramdisk_size = match init_boot_image {
        bootimg::BootImage::V3(ref hdr) => hdr.ramdisk_size as usize,
        bootimg::BootImage::V4(ref hdr) => hdr._base.ramdisk_size as usize,
        _ => {
            efi_print!(efi_entry, "V0/V1/V2 images are not supported\n");
            return Err(GblEfiError::EfiAppError(EfiAppError::Unsupported));
        }
    };
    efi_print!(efi_entry, "Has valid init_boot_a. ramdisk_size: {}\n", ramdisk_size);
    gpt_dev.read_gpt_partition(
        "init_boot_a",
        page_size as u64,
        &mut load[curr..][..ramdisk_size],
    )?;
    efi_print!(
        efi_entry,
        "init_boot_ramdisk: {:#x}, {:#x}\n",
        ramdisk_size,
        crc32(&load[curr..][..ramdisk_size])
    );
    curr = add(curr, ramdisk_size)?;

    // Load bootconfig if it is v4
    match vendor_boot_image {
        bootimg::VendorImageHeader::V4(ref hdr) => {
            let mut off: usize = 0;
            for val in [
                vendor_hdr_size,
                round_up(hdr._base.vendor_ramdisk_size, hdr._base.page_size)?,
                round_up(hdr._base.dtb_size, hdr._base.page_size)?,
                round_up(hdr.vendor_ramdisk_table_size, hdr._base.page_size)?,
            ] {
                off = add(off, val)?;
            }
            gpt_dev.read_gpt_partition(
                "vendor_boot_a",
                off as u64,
                &mut load[curr..][..hdr.bootconfig_size as usize],
            )?;
            let bootconfig_size = hdr.bootconfig_size as usize;
            efi_print!(
                efi_entry,
                "bootconfig: {:#x}, {:#x}, {:?}\n",
                bootconfig_size,
                crc32(&load[curr..][..hdr.bootconfig_size as usize]),
                &load[curr..][..hdr.bootconfig_size as usize]
            );
            curr = add(curr, hdr.bootconfig_size)?;
        }
        _ => {}
    }
    let ramdisk_end = load[curr..].as_ptr() as u64;

    let (fdt_hdr, fdt_bytes) = get_efi_fdt(&efi_entry)?.ok_or_else(|| EfiAppError::MissingFdt)?;
    efi_print!(
        efi_entry,
        "Has FDT @ {:#x}, total = {}, actual = {}\n",
        fdt_bytes.as_ptr() as usize,
        fdt_bytes.len(),
        fdt_hdr.actual_size()
    );

    let mut fdt_buffer = vec![0u8; fdt_bytes.len() + 4096];
    fdt_buffer[..fdt_bytes.len()].clone_from_slice(fdt_bytes);
    let mut fdt = Fdt::new(&mut fdt_buffer[..])?;

    // Add ramdisk range
    fdt.set_property(&["chosen"], "linux,initrd-start", &ramdisk_addr.to_be_bytes())?;
    fdt.set_property(&["chosen"], "linux,initrd-end", &ramdisk_end.to_be_bytes())?;

    // Add commandline.
    let cmdline = &cmdline[..bytes_strlen(cmdline)?];
    let vendor_cmdline = &vendor_cmdline[..bytes_strlen(vendor_cmdline)?];
    let curr_cmdline_len = match fdt.get_property(&["chosen"], "bootargs")? {
        Some(bytes) => bytes_strlen(bytes)?,
        _ => 0,
    };
    // Note: A space is needed in between as well as a null terminator.
    let new_cmdline_len = curr_cmdline_len + 1 + cmdline.len() + 1 + vendor_cmdline.len() + 1 + 1;
    let payload = fdt.resize_property(&["chosen"], "bootargs", new_cmdline_len)?;

    let mut cmdline_off: usize = curr_cmdline_len;
    payload[cmdline_off] = b' ';
    cmdline_off = add(cmdline_off, 1)?;
    // Copy over generic cmdline.
    payload[cmdline_off..][..cmdline.len()].clone_from_slice(cmdline);
    cmdline_off = add(cmdline_off, cmdline.len())?;
    payload[cmdline_off] = b' ';
    cmdline_off = add(cmdline_off, 1)?;
    // Copy over vendor cmdline.
    payload[cmdline_off..][..vendor_cmdline.len()].clone_from_slice(vendor_cmdline);
    cmdline_off = add(cmdline_off, vendor_cmdline.len())?;
    payload[cmdline_off..][..2].clone_from_slice(&[b' ', 0]);

    efi_print!(efi_entry, "{}\n", fdt);

    efi_print!(
        efi_entry,
        "Loaded kernel @ {:#x}, fdt @ {:#x}, ramdisk @ {:#x}:{:#x}\n",
        load.as_ptr() as usize,
        fdt_buffer.as_ptr() as usize,
        ramdisk_addr,
        ramdisk_end
    );

    #[cfg(target_arch = "aarch64")]
    {
        efi_print!(efi_entry, "Booting...\n");
        boot::arch::aarch64::jump_linux_el2_or_lower(load, &fdt_buffer[..]);
    }

    Ok(())
}

/// Assume a byte array is a null-terminated string and return the string length.
/// If no NULL is find, the array length is returned.
fn bytes_strlen(bytes: &[u8]) -> Result<usize> {
    Ok(bytes.iter().position(|v| *v == 0).ok_or_else(|| EfiAppError::InvalidInput)?)
}
