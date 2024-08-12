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

// TODO sergiip
#![allow(dead_code)]
#![allow(unused_variables)]
#![allow(unused_imports)]

use crate::efi_blocks::{find_block_devices, EfiMultiBlockDevices};
use avb::{IoError, IoResult, Ops, PublicKeyForPartitionInfo};
use bootimg::{BootImage, VendorImageHeader};
use core::ffi::CStr;
use core::fmt::Write;
use core::str::from_utf8;
use efi::{
    efi_print, efi_println,
    protocol::image_loading::{GblImageLoadingProtocol, ImageBuffer},
    EfiEntry,
};
use efi_types::{GblImageBuffer, GblImageInfo, PARTITION_NAME_LEN_U16};
use liberror::{Error, Result};
use safemath::SafeNum;
use uuid::Uuid;

extern crate avb_sysdeps;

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

    /// Return buffer for partition loading and verification.
    pub fn get_image_buffer(
        efi_entry: &EfiEntry,
        image_name: &str,
        size: usize,
    ) -> Result<ImageBuffer<'a>> {
        GblEfiAvbOps::get_buffer_image_loading(efi_entry, image_name, size)
            .or(GblEfiAvbOps::allocate_image_buffer(image_name, size))
    }

    /// Return buffer for partition loading and verification.
    /// Using ImageLoading protocol.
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

    /// Return buffer for partition loading and verification. Using EFI allocation.
    pub fn allocate_image_buffer(image_name: &str, size: usize) -> Result<ImageBuffer<'static>> {
        // TODO(sergiip) use single definition
        const KERNEL_ALIGNMENT: usize = 2 * 1024 * 1024;
        let size = if image_name.len() == 6 && image_name.starts_with("boot_") {
            size + KERNEL_ALIGNMENT
        } else {
            size
        };
        let mem = vec![0u8; size];
        let offset = if image_name.len() == 6 && image_name.starts_with("boot_") {
            KERNEL_ALIGNMENT - mem.as_ptr() as usize % KERNEL_ALIGNMENT
        } else {
            0
        };
        Ok(ImageBuffer::from(&mut mem.leak()[offset..]))
    }

    /// Helper to allocate buffer and load partition into it.
    ///
    /// # Arguments
    /// * `efi_entry`: EFI entry point
    /// * `partition`: name of the partition to preload
    /// * `image_header_buffer`: buffer to load image header, that contains image information.
    ///
    /// # Return
    /// * Ok(image_buffer, cmdline): `image_buffer` where partition was loaded, `cmdline` related
    /// to image (retrieved from image_header)
    /// * Err(_): on error
    // TODO(sergiip) &[u8] -> &str?
    // TODO(sergiip) add helper function to extract header information
    // TODO(sergiip) add helper for each image type
    pub fn preload_partition(
        efi_entry: &EfiEntry,
        partition: &str,
        image_header_buffer: &'b mut [u8; PAGE_SIZE],
    ) -> Result<(ImageBuffer<'a>, &'b [u8])> {
        let mut gpt_devices = find_block_devices(efi_entry)?;
        gpt_devices.read_gpt_partition_sync(partition, 0, image_header_buffer)?;

        let (image_size, image_hdr_size, cmdline) = if partition.len() == 6
            && partition.starts_with("boot_")
        {
            let image_header = BootImage::parse(&image_header_buffer[..])?;
            let (image_size, cmdline, image_hdr_size) = match image_header {
                BootImage::V3(hdr) => {
                    (hdr.kernel_size as usize, &hdr.into_ref().cmdline[..], PAGE_SIZE)
                }
                BootImage::V4(hdr) => {
                    (hdr._base.kernel_size as usize, &hdr.into_ref()._base.cmdline[..], PAGE_SIZE)
                }
                _ => {
                    efi_println!(efi_entry, "V0/V1/V2 images are not supported");
                    return Err(Error::Unsupported);
                }
            };
            efi_println!(efi_entry, "image size: {}", image_size);
            efi_println!(efi_entry, "image cmdline: \"{}\"", from_utf8(cmdline).unwrap());

            (image_size, image_hdr_size, cmdline)
        } else if partition.len() == 11 && partition.starts_with("init_boot_") {
            let image_header = BootImage::parse(&image_header_buffer[..])?;
            let (image_size, cmdline, image_hdr_size) = match image_header {
                BootImage::V3(hdr) => {
                    (hdr.ramdisk_size as usize, &hdr.into_ref().cmdline[..], PAGE_SIZE)
                }
                BootImage::V4(hdr) => {
                    (hdr._base.ramdisk_size as usize, &hdr.into_ref()._base.cmdline[..], PAGE_SIZE)
                }
                _ => {
                    efi_println!(efi_entry, "V0/V1/V2 images are not supported");
                    return Err(Error::Unsupported);
                }
            };
            efi_println!(efi_entry, "image size: {}", image_size);
            efi_println!(efi_entry, "image cmdline: \"{}\"", from_utf8(cmdline).unwrap());

            (image_size, image_hdr_size, cmdline)
        } else if partition.len() == 13 && partition.starts_with("vendor_boot_") {
            let vendor_boot_header = VendorImageHeader::parse(&image_header_buffer[..])?;
            let (image_size, cmdline, image_hdr_size) = match vendor_boot_header {
                VendorImageHeader::V3(hdr) => {
                    let img_size = hdr.vendor_ramdisk_size as usize;
                    let hdr_size = SafeNum::from(hdr.bytes().len())
                        .round_up(hdr.page_size)
                        .try_into()
                        .map_err(Error::from)?;
                    (img_size, &hdr.into_ref().cmdline[..], hdr_size)
                }
                VendorImageHeader::V4(hdr) => {
                    let img_size = hdr._base.vendor_ramdisk_size as usize;
                    let hdr_size = SafeNum::from(hdr.bytes().len())
                        .round_up(hdr._base.page_size)
                        .try_into()
                        .map_err(Error::from)?;
                    (img_size, &hdr.into_ref()._base.cmdline[..], hdr_size)
                }
            };
            efi_println!(efi_entry, "vendor ramdisk size: {}", image_size);
            efi_println!(efi_entry, "vendor cmdline: \"{}\"", from_utf8(cmdline).unwrap());
            (image_size, image_hdr_size, cmdline)
        } else {
            efi_println!(
                efi_entry,
                "Unsupported partition preload: \"{partition}\"({})",
                partition.len()
            );
            return Err(Error::Unsupported);
        };

        let mut image_buffer = GblEfiAvbOps::get_image_buffer(efi_entry, partition, image_size)?;
        image_buffer.set_used(image_hdr_size.try_into().unwrap())?;
        gpt_devices.read_gpt_partition_sync(
            partition,
            image_hdr_size.try_into().unwrap(),
            image_buffer.used(),
        )?;

        Ok((image_buffer, cmdline))
    }
}

const PAGE_SIZE: usize = 4096; // V3/V4 image has fixed page size 4096;

struct ImageInfo<'a> {
    image_size: usize,
    cmdline: &'a [u8],
    hdr_size: usize,
}

use core::result;
/// A helper function for converting CStr to str
fn cstr_to_str<E>(s: &CStr, err: E) -> result::Result<&str, E> {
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
