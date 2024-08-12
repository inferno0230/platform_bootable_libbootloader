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

// This is an example implementation of the libavb rust wrapper backend in the EFI environment. It
// is mainly for use by the boot demo. Eventually, these backends will be implemented from the
// `GblOps` interface in libgbl, where EFI services will be one level lower as its backend instead.

use crate::efi_blocks::{find_block_devices, EfiMultiBlockDevices};
use alloc::alloc::{alloc, handle_alloc_error, Layout};
use avb::{IoError, IoResult, Ops, PublicKeyForPartitionInfo};
use bootimg::{BootImage, VendorImageHeader};
use core::ffi::CStr;
use core::fmt::Write;
use core::slice::from_raw_parts_mut;
use efi::{
    efi_print, efi_println,
    protocol::image_loading::{GblImageLoadingProtocol, ImageBuffer},
    EfiEntry,
};
use efi_types::{GblImageInfo, PARTITION_NAME_LEN_U16};
use liberror::{Error, Result};
use safemath::SafeNum;
use uuid::Uuid;

extern crate avb_sysdeps;

pub const PAGE_SIZE: usize = 4096; // V3/V4 image has fixed page size 4096;

pub struct GblEfiAvbOps<'a, 'b> {
    gpt_dev: &'b mut EfiMultiBlockDevices<'a>,
    preloaded_partitions: Option<&'b [(&'b str, &'b [u8])]>,
}

impl<'a, 'b> GblEfiAvbOps<'a, 'b> {
    pub fn new(
        gpt_dev: &'b mut EfiMultiBlockDevices<'a>,
        preloaded_partitions: Option<&'b [(&'b str, &'b [u8])]>,
    ) -> Self {
        Self { gpt_dev, preloaded_partitions }
    }

    /// Returns the size of a partition.
    fn partition_size(&mut self, partition: &str) -> IoResult<u64> {
        Ok(self
            .gpt_dev
            .find_partition(partition)
            .map_err(|_| IoError::NoSuchPartition)?
            .size()
            .map_err(|_| IoError::NoSuchPartition)?)
    }

    /// Get Image Buffer for specific image name.
    ///
    /// First EFI Image Loading protocol used to get buffer for the image. If it fails or not
    /// available then the buffer is allocated using provided allocator.
    ///
    /// # Arguments
    /// * `efi_entry` - EFI entry
    /// * `image_name` - image name to differentiate the buffer properties
    /// * `size` - requested buffer size
    ///
    /// # Return
    /// * Ok(ImageBuffer) - Return buffer for partition loading and verification.
    /// * Err(_) - on error
    pub fn get_image_buffer(
        efi_entry: &EfiEntry,
        image_name: &str,
        size: usize,
    ) -> Result<ImageBuffer<'a>> {
        GblEfiAvbOps::get_buffer_image_loading(efi_entry, image_name, size)
            .or(GblEfiAvbOps::allocate_image_buffer(image_name, size))
    }

    /// Get buffer for partition loading and verification.
    /// Uses GBL EFI ImageLoading protocol.
    ///
    /// # Arguments
    /// * `efi_entry` - EFI entry
    /// * `image_name` - image name to differentiate the buffer properties
    /// * `size` - requested buffer size
    ///
    /// # Return
    /// * Ok(ImageBuffer) - Return buffer for partition loading and verification.
    /// * Err(_) - on error
    fn get_buffer_image_loading(
        efi_entry: &EfiEntry,
        image_name: &str,
        size: usize,
    ) -> Result<ImageBuffer<'a>> {
        let mut image_type = [0u16; PARTITION_NAME_LEN_U16];
        image_type.iter_mut().zip(image_name.encode_utf16()).for_each(|(dst, src)| {
            *dst = src;
        });
        let image_info = GblImageInfo { ImageType: image_type, SizeBytes: size };
        efi_entry
            .system_table()
            .boot_services()
            .find_first_and_open::<GblImageLoadingProtocol>()?
            .get_buffer(&image_info)
            .or(Err(Error::Other(Some("failed to get buffer"))))
    }

    /// Get buffer for partition loading and verification.
    /// Uses provided allocator.
    ///
    /// # Arguments
    /// * `efi_entry` - EFI entry
    /// * `image_name` - image name to differentiate the buffer properties
    /// * `size` - requested buffer size
    ///
    /// # Return
    /// * Ok(ImageBuffer) - Return buffer for partition loading and verification.
    /// * Err(_) - on error
    fn allocate_image_buffer(image_name: &str, size: usize) -> Result<ImageBuffer<'static>> {
        const KERNEL_ALIGNMENT: usize = 2 * 1024 * 1024;
        const FDT_ALIGNMENT: usize = 8;
        const BOOTCMD_SIZE: usize = 16 * 1024;
        let size = match image_name {
            "boot" => size,
            "ramdisk" => size + BOOTCMD_SIZE, // Add extra space for bootcmd
            _ => size,
        };
        let align = match image_name {
            "boot" => KERNEL_ALIGNMENT,
            "fdt" => FDT_ALIGNMENT,
            _ => 1,
        };

        let layout = Layout::from_size_align(size, align)
            .or(Err(Error::Other(Some("Layout creation failed"))))?;
        // SAFETY:
        // `layout` must meet size and align requirements. This is checked by `from_size_align`. If
        // requirements are not met it returns error and doesn't reach allocation.
        //
        // # Return
        // Null - if something went wrong. We check for it and call `handle_alloc_error` which will
        // panic.
        // address - starting address of layout.size-bytes region of memory aligned to layout.align
        // Memory region is not initialized, which is fine for use case of buffer which we need to
        // fill first. There is no expectation of data to be zeroed.
        let ptr = unsafe { alloc(layout) };
        if ptr.is_null() {
            handle_alloc_error(layout);
        }

        // SAFETY:
        // `ptr` - must be valid pointer to start of memory region of `size`-bytes.
        // `size` - valid size of the memory region
        //
        // `ptr` is checked not to be Null, otherwise panic occurs. If [alloc] failed to get region
        // of memory of valid size we would get Null and catch it before.
        //
        // # Return
        // `buf` - mut slice of buffer - &mut [u8; size] at allocated memory region. Buffer is not
        // initialized, which is fine since we use it as buffer to read into. There is no
        // expectation of content to be zeroed.
        let buf = unsafe { from_raw_parts_mut(ptr, size) };

        Ok(ImageBuffer::from(buf))
    }

    /// Helper to allocate buffer and load partition into it.
    ///
    /// # Arguments
    /// * `efi_entry`: EFI entry point
    /// * `partition`: name of the partition to preload
    /// * `image_header_buffer`: buffer to load image header, that contains image information.
    /// * `image_buffer`: optional buffer to load image. If not provided one will be allocated
    /// using [get_image_buffer]
    ///
    /// # Return
    /// * Ok(image_buffer, cmdline): `image_buffer` where partition was loaded, `cmdline` related
    /// to image (retrieved from image_header)
    /// * Err(_): on error
    pub fn preload_partition(
        efi_entry: &EfiEntry,
        partition: &str,
        image_header_buffer: &'b mut [u8; PAGE_SIZE],
        image_buffer: Option<ImageBuffer<'a>>,
    ) -> Result<(ImageBuffer<'a>, &'b [u8])> {
        let mut gpt_devices = find_block_devices(efi_entry)?;
        gpt_devices.read_gpt_partition_sync(partition, 0, image_header_buffer)?;

        let (image_hdr_size, image_size, cmdline) = if is_partition_boot(partition) {
            extract_header_boot(efi_entry, image_header_buffer)?
        } else if is_partition_init_boot(partition) {
            extract_header_init_boot(efi_entry, image_header_buffer)?
        } else if is_partition_vendor_boot(partition) {
            extract_header_vendor_boot(efi_entry, image_header_buffer)?
        } else {
            efi_println!(
                efi_entry,
                "Unsupported partition preload: \"{partition}\"({})",
                partition.len()
            );
            return Err(Error::Unsupported);
        };

        let mut image_buffer = match image_buffer {
            Some(buf) => buf,
            None => GblEfiAvbOps::get_image_buffer(
                efi_entry,
                partition_to_image_name(partition),
                image_size,
            )?,
        };
        gpt_devices.read_gpt_partition_sync(
            partition,
            image_hdr_size.try_into().unwrap(),
            &mut image_buffer.tail()[..image_size],
        )?;
        image_buffer.add_used(image_size)?;

        Ok((image_buffer, cmdline))
    }
}

// Helper to extract boot information from BootImage header.
//
// # Arguments
// * `efi_entry` - EFI entry
// * `image_header_buffer` - buffer to read image header into it
//
// # Return
// * Ok((hdr_size, image_size, cmdline)) - on success returns image headre size, image size and
// cmdline &str.
// * Err(_) - on error
fn extract_header_boot<'b>(
    efi_entry: &EfiEntry,
    image_header_buffer: &'b mut [u8; PAGE_SIZE],
) -> Result<(usize, usize, &'b [u8])> {
    let image_header = BootImage::parse(&image_header_buffer[..])?;
    match image_header {
        BootImage::V3(hdr) => {
            Ok((PAGE_SIZE, hdr.kernel_size as usize, &hdr.into_ref().cmdline[..]))
        }
        BootImage::V4(hdr) => {
            Ok((PAGE_SIZE, hdr._base.kernel_size as usize, &hdr.into_ref()._base.cmdline[..]))
        }
        _ => {
            efi_println!(efi_entry, "V0/V1/V2 images are not supported");
            Err(Error::Unsupported)
        }
    }
}

// Helper to extract init_boot information from BootImage header.
//
// # Arguments
// * `efi_entry` - EFI entry
// * `image_header_buffer` - buffer to read image header into it
//
// # Return
// * Ok((hdr_size, image_size, cmdline)) - on success returns image headre size, image size and
// cmdline &str.
// * Err(_) - on error
fn extract_header_init_boot<'b>(
    efi_entry: &EfiEntry,
    image_header_buffer: &'b mut [u8; PAGE_SIZE],
) -> Result<(usize, usize, &'b [u8])> {
    let image_header = BootImage::parse(&image_header_buffer[..])?;
    match image_header {
        BootImage::V3(hdr) => {
            Ok((PAGE_SIZE, hdr.ramdisk_size as usize, &hdr.into_ref().cmdline[..]))
        }
        BootImage::V4(hdr) => {
            Ok((PAGE_SIZE, hdr._base.ramdisk_size as usize, &hdr.into_ref()._base.cmdline[..]))
        }
        _ => {
            efi_println!(efi_entry, "V0/V1/V2 images are not supported");
            Err(Error::Unsupported)
        }
    }
}

// Helper to extract vendor_boot information from VondorImageHeader header.
//
// # Arguments
// * `efi_entry` - EFI entry
// * `image_header_buffer` - buffer to read image header into it
//
// # Return
// * Ok((hdr_size, image_size, cmdline)) - on success returns image headre size, image size and
// cmdline &str.
// * Err(_) - on error
fn extract_header_vendor_boot<'b>(
    _efi_entry: &EfiEntry,
    image_header_buffer: &'b mut [u8; PAGE_SIZE],
) -> Result<(usize, usize, &'b [u8])> {
    let vendor_boot_header = VendorImageHeader::parse(&image_header_buffer[..])?;
    match vendor_boot_header {
        VendorImageHeader::V3(hdr) => {
            let img_size = hdr.vendor_ramdisk_size as usize;
            let hdr_size = SafeNum::from(hdr.bytes().len())
                .round_up(hdr.page_size)
                .try_into()
                .map_err(Error::from)?;
            Ok((hdr_size, img_size, &hdr.into_ref().cmdline[..]))
        }
        VendorImageHeader::V4(hdr) => {
            let img_size = hdr._base.vendor_ramdisk_size as usize;
            let hdr_size = SafeNum::from(hdr.bytes().len())
                .round_up(hdr._base.page_size)
                .try_into()
                .map_err(Error::from)?;
            Ok((hdr_size, img_size, &hdr.into_ref()._base.cmdline[..]))
        }
    }
}

/// A helper function for converting CStr to str
fn cstr_to_str<E>(s: &CStr, err: E) -> core::result::Result<&str, E> {
    Ok(s.to_str().map_err(|_| err)?)
}

impl<'b> Ops<'b> for GblEfiAvbOps<'_, 'b> {
    fn read_from_partition(
        &mut self,
        partition: &CStr,
        offset: i64,
        buffer: &mut [u8],
    ) -> IoResult<usize> {
        let part_str = cstr_to_str(partition, IoError::NoSuchPartition)?;
        let partition_size: u64 =
            self.partition_size(part_str)?.try_into().map_err(|_| IoError::Oom)?;
        let read_off: u64 = match offset < 0 {
            true => {
                partition_size.checked_sub(offset.abs() as u64).ok_or(IoError::InvalidValueSize)?
            }
            _ => offset.try_into().map_err(|_| IoError::InvalidValueSize)?,
        };
        self.gpt_dev
            .read_gpt_partition_sync(part_str, read_off, buffer)
            .map_err(|_| IoError::Io)?;
        Ok(buffer.len())
    }

    fn get_preloaded_partition(&mut self, partition: &CStr) -> IoResult<&'b [u8]> {
        let part_str = cstr_to_str(partition, IoError::NotImplemented)?;
        Ok(self
            .preloaded_partitions
            .ok_or(IoError::NotImplemented)?
            .iter()
            .find(|(name, _)| *name == part_str)
            .ok_or(IoError::NotImplemented)?
            .1)
    }

    fn validate_vbmeta_public_key(
        &mut self,
        _public_key: &[u8],
        _public_key_metadata: Option<&[u8]>,
    ) -> IoResult<bool> {
        // Not supported until we add our GBL specific EFI protocol that does this.
        Ok(true)
    }

    fn read_rollback_index(&mut self, _rollback_index_location: usize) -> IoResult<u64> {
        // Not supported until we add our GBL specific EFI protocol that does this.
        Ok(0)
    }

    fn write_rollback_index(
        &mut self,
        _rollback_index_location: usize,
        _index: u64,
    ) -> IoResult<()> {
        // Not supported until we add our GBL specific EFI protocol that does this.
        Ok(())
    }

    fn read_is_device_unlocked(&mut self) -> IoResult<bool> {
        // Not supported until we add our GBL specific EFI protocol that does this.
        // For now always consider unlocked.
        Ok(true)
    }

    fn get_unique_guid_for_partition(&mut self, partition: &CStr) -> IoResult<Uuid> {
        let part_str = cstr_to_str(partition, IoError::NoSuchPartition)?;
        let ptn = self.gpt_dev.find_partition(part_str).map_err(|_| IoError::NoSuchPartition)?;
        Ok(Uuid::from_bytes(ptn.gpt_entry().guid))
    }

    fn get_size_of_partition(&mut self, partition: &CStr) -> IoResult<u64> {
        match self.get_preloaded_partition(partition) {
            Ok(img) => Ok(img.len().try_into().unwrap()),
            _ => {
                let part_str = cstr_to_str(partition, IoError::NoSuchPartition)?;
                self.partition_size(part_str)
            }
        }
    }

    fn read_persistent_value(&mut self, _name: &CStr, _value: &mut [u8]) -> IoResult<usize> {
        // Not supported until we add our GBL specific EFI protocol that does this.
        unimplemented!();
    }

    fn write_persistent_value(&mut self, _name: &CStr, _value: &[u8]) -> IoResult<()> {
        // Not supported until we add our GBL specific EFI protocol that does this.
        unimplemented!();
    }

    fn erase_persistent_value(&mut self, _name: &CStr) -> IoResult<()> {
        // Not supported until we add our GBL specific EFI protocol that does this.
        unimplemented!();
    }

    fn validate_public_key_for_partition(
        &mut self,
        _partition: &CStr,
        _public_key: &[u8],
        _public_key_metadata: Option<&[u8]>,
    ) -> IoResult<PublicKeyForPartitionInfo> {
        // Not supported until we add our GBL specific EFI protocol that does this.
        unimplemented!();
    }
}

fn is_partition_boot(name: &str) -> bool {
    name.len() == 6 && name.starts_with("boot_")
}

fn is_partition_init_boot(name: &str) -> bool {
    name.len() == 11 && name.starts_with("init_boot_")
}

fn is_partition_vendor_boot(name: &str) -> bool {
    name.len() == 13 && name.starts_with("vendor_boot_")
}

fn partition_to_image_name(partition: &str) -> &str {
    if is_partition_boot(partition) {
        "boot"
    } else if is_partition_init_boot(partition) || is_partition_vendor_boot(partition) {
        "ramdisk"
    } else {
        partition
    }
}
