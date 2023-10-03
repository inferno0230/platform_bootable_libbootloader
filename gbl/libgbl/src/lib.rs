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

// TODO test different approach to Ops passing (e.g. as trait for GBL)
// TODO state machine?

//! # Generic Boot Loader (gbl) Library
//!
//! TODO: documentation.
//!
//! The intended users of this library are firmware, bootloader, and bring-up teams at OEMs and SOC Vendors

// This code is intended for use in bootloaders that typically will not support
// the Rust standard library
#![cfg_attr(not(test), no_std)]
// TODO(sergiip) return warning for unused partitions
#![allow(unused_variables, dead_code)]
// TODO(sergiip) Adding ZBI library usage to check dependencies
extern crate zbi;

use core::fmt::{Debug, Display, Formatter};

pub mod boot_mode;
pub mod boot_reason;
pub mod error;
pub mod ops;

pub use boot_mode::BootMode;
pub use boot_reason::KnownBootReason;
pub use error::{Error, Result};
pub use ops::GblOps;

pub use ops::DEFAULT_OPS;

// TODO(sergiip) Replace placeholders with actual structures: https://r.android.com/2721974, etc
/// TODO(sergiip) placeholder type
pub struct Partition {}
/// TODO(sergiip) placeholder type
pub struct InfoStruct {}
/// TODO(sergiip) placeholder type
pub struct AvbDescriptor {
    // should be in bindgen from external/avb/libavb/avb_descriptor.h (AvbChainPartitionDescriptor)
    /// TODO placeholder for type (could be string)
    partition_type: u32,
    /// Address partition was loaded to
    address: usize,
    /// Size of the loaded partition in memory
    size: usize,
}
/// TODO(sergiip) placeholder type
pub struct AvbVerificationFlags(u32); // AvbVBMetaImageFlags from external/avb/libavb/avb_vbmeta_image.h

// Union doesn't allow having slices. Since types inside should implement Copy
pub struct Buffer {
    pub address: usize,
    pub size: usize,
    // verified - no need
    // type so that we can convert it to types
}

/// Boot Image in memory
pub struct BootImage<'a>(&'a mut [u8]);

/// Vendor Boot Image in memory
pub struct VendorBootImage<'a>(&'a mut [u8]);

/// Init Boot Image in memory
pub struct InitBootImage<'a>(&'a mut [u8]);

/// Kernel Image in memory
pub struct KernelImage<'a>(&'a mut [u8]);

/// Ramdisk in memory
pub struct Ramdisk<'a>(&'a mut [u8]);
/// Bootconfig in memory
pub struct Bootconfig<'a>(&'a mut [u8]);
/// DTB in memory
pub struct Dtb<'a>(&'a mut [u8]);

pub fn get_boot_image<'b>(avb_descriptor: &'b mut AvbDescriptor) -> Option<BootImage<'b>> {
    // TODO check if avb descriptor is for boot image
    // if avb_descriptor.partition_type == "boot" {
    if true {
        // SAFETY: Creating slice from address/size used to load partition to memory
        BootImage(unsafe {
            core::slice::from_raw_parts_mut(avb_descriptor.address as *mut u8, avb_descriptor.size)
        });
    }
    None
}

pub fn get_vendor_boot_image<'b>(
    avb_descriptor: &'b mut AvbDescriptor,
) -> Option<VendorBootImage<'b>> {
    // TODO check if avb descriptor is for vendor boot image
    // if avb_descriptor.partition_type == "vendoor_boot" {
    if true {
        // SAFETY: Creating slice from address/size used to load partition to memory
        VendorBootImage(unsafe {
            core::slice::from_raw_parts_mut(avb_descriptor.address as *mut u8, avb_descriptor.size)
        });
    }
    None
}

pub fn get_init_boot_image<'b>(avb_descriptor: &'b mut AvbDescriptor) -> Option<InitBootImage<'b>> {
    // TODO check if avb descriptor is for init boot image
    // if avb_descriptor.partition_type == "init_boot" {
    if true {
        // SAFETY: Creating slice from address/size used to load partition to memory
        InitBootImage(unsafe {
            core::slice::from_raw_parts_mut(avb_descriptor.address as *mut u8, avb_descriptor.size)
        });
    }
    None
}

pub fn get_kernel_image<'b>(avb_descriptor: &'b mut AvbDescriptor) -> Option<KernelImage<'b>> {
    // TODO check if avb descriptor is for kernel
    // if avb_descriptor.partition_type == "kernel" {
    if true {
        // SAFETY: Creating slice from address/size used to load partition to memory
        KernelImage(unsafe {
            core::slice::from_raw_parts_mut(avb_descriptor.address as *mut u8, avb_descriptor.size)
        });
    }
    None
}

// TODO(sergiip) Boot slot placeholder
#[derive(Debug, PartialEq)]
#[repr(u32)]
/// Boot slots used by ABR model
pub enum BootSlot {
    /// '_a'
    A = 0,
    /// '_b'
    B = 1,
}

impl Display for BootSlot {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        let str = match self {
            BootSlot::A => "a",
            BootSlot::B => "b",
        };
        write!(f, "{str}")
    }
}

const BOOT_IMAGE_ADDRESS: usize = 0x1000_0000;
const BOOT_IMAGE_SIZE: usize = 0x1000_0000;
const KERNEL_LOAD_ADDRESS: usize = 0x2000_0000;
const KERNEL_LOAD_SIZE: usize = 0x1000_0000;
const VENDOR_BOOT_IMAGE_ADDRESS: usize = 0x3000_0000;
const VENDOR_BOOT_IMAGE_SIZE: usize = 0x1000_0000;
const INIT_BOOT_IMAGE_ADDRESS: usize = 0x4000_0000;
const INIT_BOOT_IMAGE_SIZE: usize = 0x1000_0000;
const RAMDISK_LOAD_ADDRESS: usize = 0x5000_0000;
const RAMDISK_LOAD_SIZE: usize = 0x1000_0000;
const BOOTCONFIG_LOAD_ADDRESS: usize = 0x6000_0000;
const BOOTCONFIG_LOAD_SIZE: usize = 0x1000_0000;
const DTB_LOAD_ADDRESS: usize = 0x7000_0000;
const DTB_LOAD_SIZE: usize = 0x1000_0000;

#[derive(Debug)]
/// GBL object that provides implementation of helpers for boot process.
pub struct Gbl<'a> {
    ops: &'a mut dyn GblOps,
    image_verification: bool,
}

impl<'a> Gbl<'a> {
    fn new<'b>(ops: &'b mut impl GblOps) -> Gbl<'a>
    where
        'b: 'a,
    {
        Gbl { ops, image_verification: true }
    }

    fn new_no_verification<'b>(ops: &'b mut impl GblOps) -> Gbl<'a>
    where
        'b: 'a,
    {
        Gbl { ops, image_verification: false }
    }
}

impl<'a> Gbl<'a> {
    /// Get Boot Mode
    ///
    /// # Returns
    ///
    /// * `Ok(())` - on success
    /// * `Err(Error)` - on failure
    pub fn get_boot_mode(&self) -> Result<BootMode> {
        unimplemented!();
    }

    /// Reset Boot Mode (strictly reset generic android struct - not vendor specific)
    ///
    /// # Returns
    ///
    /// * `Ok(())` - on success
    /// * `Err(Error)` - on failure
    pub fn reset_boot_mode(&mut self) -> Result<()> {
        unimplemented!();
    }

    /// Get Boot Slot
    ///
    /// # Returns
    ///
    /// * `Ok(&str)` - Slot Suffix as [BootSolt] enum
    /// * `Err(Error)` - on failure
    pub fn get_boot_slot(&self) -> Result<BootSlot> {
        unimplemented!();
    }

    /// Verify + Load Image Into memory
    ///
    /// Load from disk, validate with AVB
    ///
    /// # Arguments
    ///   * `partitions` - Partitions to verify
    ///   * `avb_verification_flags` - AVB verification flags/options
    ///   * `boot_slot` - Optional Boot Slot
    ///   * `load_buffers` - Optional buffers to load image
    ///
    /// # Returns
    ///
    /// * `Ok(&[avb_descriptor])` - Array of AVB Descriptors - AVB return codes, partition name, image load address, image size, AVB Footer contents (version details, etc.)
    /// * `Err(Error)` - on failure
    //TODO(sergiip): avb descriptor slice to return type?
    //TODO(sergiip): lifetime for AvbDescriptor? maybe change to array?
    pub fn load_and_verify_image<'b>(
        &self,
        partitions: &'b [Partition],
        avb_verification_flags: AvbVerificationFlags,
        boot_slot: Option<&BootSlot>,
        load_buffers: Option<&[&mut [u8]]>,
    ) -> Result<&'b mut [AvbDescriptor]>
    where
        'a: 'b,
    {
        // TODO(sergiip) check that provided buffers don't overlap.
        unimplemented!();
    }

    /// Info Load
    ///
    /// Unpack boot image in RAM
    ///
    /// # Arguments
    ///   * `boot_image_buffer` - Buffer that contains (Optionally Verified) Boot Image
    ///   * `boot_mode` - Boot Mode
    ///   * `boot_slot` - [Optional] Boot Slot
    ///
    /// # Returns
    ///
    /// * `Ok(InfoStruct)` - Info Struct (Concatenated kernel commandline - includes slot, bootconfig selection, normal_mode, Concatenated bootconfig) on success
    /// * `Err(Error)` - on failure
    pub fn unpack_boot_image(
        &self,
        boot_image_buffer: &BootImage,
        boot_mode: &BootMode,
        boot_slot: Option<&BootSlot>,
    ) -> Result<InfoStruct> {
        unimplemented!();
    }

    /// Kernel Load
    ///
    /// Prepare kernel in RAM for booting
    ///
    /// # Arguments
    ///   * `info` - Info Struct from Info Load
    ///   * `image_buffer` - Buffer that contains (Verified) Boot Image
    ///   * `load_buffer` - Kernel Load buffer
    ///
    /// # Returns
    ///
    /// * `Ok(())` - on success
    /// * `Err(Error)` - on failure
    pub fn kernel_load(
        &self,
        info: &InfoStruct,
        image_buffer: BootImage,
        load_buffer: &mut [u8],
    ) -> Result<KernelImage> {
        unimplemented!();
    }

    /// Ramdisk + Bootconfig Load
    ///
    /// Kernel Load
    /// (Could break this into a RD and Bootconfig specific function each, TBD)
    /// Prepare ramdisk/bootconfig in RAM for booting
    ///
    /// # Arguments
    ///   * `info` - Info Struct from Info Load
    ///   * `vendor_boot_image_buffer` - Buffer that contains (Verified) Vendor Boot Image
    ///   * `init_boot_image_buffer` - Buffer that contains (Verified) Init Boot Image
    ///   * `ramdisk_load_buffer` - Ramdisk Load buffer (not compressed)
    ///   * `bootconfig_load_buffer` - Bootconfig Load buffer (not compressed). This bootconfig will have data added at the end to include bootloader specific options such as force_normal_boot and other other android specific details
    ///
    /// # Returns
    ///
    /// * `Ok(&str)` - on success returns Kernel command line
    /// * `Err(Error)` - on failure
    //TODO(sergiip): what is kernel cmdline result? is it just string?do we allocate it here? We
    //need input buffer to print to since we are not no_std
    pub fn ramdisk_bootconfig_load(
        &self,
        info: &InfoStruct,
        vendor_boot_image_buffer: &mut [u8],
        init_boot_image_buffer: &mut [u8],
        ramdisk_load_buffer: &mut [u8],
        bootconfig_load_buffer: &mut [u8],
    ) -> Result<&'static str> {
        unimplemented!();
    }

    /// DTB Update And Load
    ///
    /// Prepare DTB in RAM for booting
    ///
    /// # Arguments
    ///   * `info` - Info Struct from Info Load
    ///   * `vendor_boot_image_buffer` - Buffer that contains (Verified) Vendor Boot Image
    ///
    /// # Returns
    ///
    /// * `Ok()` - on success
    /// * `Err(Error)` - on failure
    pub fn dtb_update_and_load(
        &self,
        info: &InfoStruct,
        vendor_boot_image_buffer: VendorBootImage,
    ) -> Result<Dtb> {
        unimplemented!();
    }

    /// Kernel Jump
    ///
    ///
    /// # Arguments
    ///   * `kernel_load_buffer` - Kernel Load buffer
    ///   * `ramdisk_bootconfi_load_buffer` - Concatenated Ramdisk, (Bootconfig if present) Load
    ///   buffer
    ///   * `dtb_load_buffer` - DTB Load buffer
    ///
    /// # Returns
    ///
    /// * doesn't return on success
    /// * `Err(Error)` - on failure
    pub fn kernel_jump(
        &self,
        kernel_load_buffer: KernelImage,
        ramdisk_load_buffer: Ramdisk,
        dtb_load_buffer: Dtb,
    ) -> Result<()> {
        // TODO use nevertype when it is stable https://github.com/serde-rs/serde/issues/812
        unimplemented!();
    }

    /// Load, verify, and boot
    ///
    /// Wrapper around the above functions for devices that don't need custom behavior between each step
    ///
    /// # Arguments
    ///   * `partitions` - Partitions to verify
    ///   * `avb_verification_flags` - AVB verification flags/options
    ///
    /// # Returns
    ///
    /// * doesn't return on success
    /// * `Err(Error)` - on failure
    pub fn load_verify_boot(
        &mut self,
        partitions: &[Partition],
        avb_verification_flags: AvbVerificationFlags,
    ) -> Result<()> {
        // TODO use nevertype when it is stable https://github.com/serde-rs/serde/issues/812

        let boot_mode = self.get_boot_mode()?;
        self.reset_boot_mode()?;

        // TODO(sergiip) should fastboot be handled here?
        if boot_mode == BootMode::Bootloader {
            let res = self.ops.do_fastboot();
            match res {
                // Fastboot is not available so we try continue
                Err(Error::NotImplemented) => (),
                // Fail on any other error
                Err(e) => return Err(e),
                // TODO use nevertype when it is stable
                Ok(_) => panic!("do_fastboot() shouldn't return"),
            }
        }

        let boot_image_buffer =
            // SAFETY: This is example of address to use for memory region
            unsafe { core::slice::from_raw_parts_mut(BOOT_IMAGE_ADDRESS as *mut u8, BOOT_IMAGE_SIZE) };
        let vendor_boot_image_buffer =
            // SAFETY: This is example of address to use for memory region
            unsafe { core::slice::from_raw_parts_mut(VENDOR_BOOT_IMAGE_ADDRESS as *mut u8, VENDOR_BOOT_IMAGE_SIZE) };
        let init_boot_image_buffer =
            // SAFETY: This is example of address to use for memory region
            unsafe { core::slice::from_raw_parts_mut(INIT_BOOT_IMAGE_ADDRESS as *mut u8, INIT_BOOT_IMAGE_SIZE) };
        let boot_slot = self.get_boot_slot()?;
        let avb_descriptors = self.load_and_verify_image(
            partitions,
            AvbVerificationFlags(0),
            Some(&boot_slot),
            Some(&[boot_image_buffer, vendor_boot_image_buffer, init_boot_image_buffer]),
        )?;

        // TODO(sergiip) there should be nicer way to extract types from descriptors
        let mut boot_image: Option<BootImage> = None;
        let mut vendor_boot_image: Option<VendorBootImage> = None;
        let mut init_boot_image: Option<InitBootImage> = None;
        let descriptors = &mut avb_descriptors;
        for desc in avb_descriptors.iter_mut() {
            if boot_image.is_none() {
                boot_image = get_boot_image(&mut *desc);
                if boot_image.is_some() {
                    continue;
                }
            }
            if vendor_boot_image.is_none() {
                vendor_boot_image = get_vendor_boot_image(&mut *desc);
                if vendor_boot_image.is_some() {
                    continue;
                }
            }
            if init_boot_image.is_none() {
                init_boot_image = get_init_boot_image(&mut *desc);
                if init_boot_image.is_some() {
                    continue;
                }
            }
        }
        let boot_image = boot_image.ok_or(Error::MissingImage)?;
        let vendor_boot_image = vendor_boot_image.ok_or(Error::MissingImage)?;
        let init_boot_image = init_boot_image.ok_or(Error::MissingImage)?;

        let info_struct = self.unpack_boot_image(&boot_image, &boot_mode, Some(&boot_slot))?;

        let kernel_load_buffer =
            // SAFETY: This is example of address to use for memory region
            unsafe { core::slice::from_raw_parts_mut(KERNEL_LOAD_ADDRESS as *mut u8, KERNEL_LOAD_SIZE) };
        let kernel_image = self.kernel_load(&info_struct, boot_image, kernel_load_buffer)?;

        let ramdisk_load_buffer =
            // SAFETY: This is example of address to use for memory region
            unsafe { core::slice::from_raw_parts_mut(RAMDISK_LOAD_ADDRESS as *mut u8, RAMDISK_LOAD_SIZE) };
        let bootconfig_load_buffer =
            // SAFETY: This is example of address to use for memory region
            unsafe { core::slice::from_raw_parts_mut(BOOTCONFIG_LOAD_ADDRESS as *mut u8, BOOTCONFIG_LOAD_SIZE) };
        let cmd_line = self.ramdisk_bootconfig_load(
            &info_struct,
            vendor_boot_image_buffer,
            init_boot_image_buffer,
            ramdisk_load_buffer,
            bootconfig_load_buffer,
        )?;

        self.dtb_update_and_load(&info_struct, vendor_boot_image)?;

        let dtb_load_buffer =
            // SAFETY: This is example of address to use for memory region
            unsafe { core::slice::from_raw_parts_mut(DTB_LOAD_ADDRESS as *mut u8, DTB_LOAD_SIZE) };
        // TODO(sergiip) need to check if we can return Dtb and Ramdisk from other functions (like ramdisk_bootconfig_load)
        let dtb = Dtb(dtb_load_buffer);
        let ramdisk = Ramdisk(ramdisk_load_buffer);
        self.kernel_jump(kernel_image, ramdisk, dtb)
    }
}

impl<'a> Default for Gbl<'a> {
    fn default() -> Self {
        // TODO(sergiip) if default implementation does SW digest we need to revisit safety
        // SAFETY: `DEFAULT_OPS` just returns `NotImplemented` for all call
        Self { ops: unsafe { &mut DEFAULT_OPS }, image_verification: true }
    }
}

#[cfg(test)]
mod tests {
    extern crate itertools;

    use super::*;
    use itertools::Itertools;

    type MemRange = (usize, usize);

    // Check if ranges overlap
    // Range is in form of [lower, upper)
    fn is_overlap(a: MemRange, b: MemRange) -> bool {
        !((b.1 <= a.0) || (a.1 <= b.0))
    }

    #[test]
    fn test_default_memory_regions() {
        let memory_ranges = [
            (BOOT_IMAGE_ADDRESS, BOOT_IMAGE_ADDRESS + BOOT_IMAGE_SIZE),
            (KERNEL_LOAD_ADDRESS, KERNEL_LOAD_ADDRESS + KERNEL_LOAD_SIZE),
            (VENDOR_BOOT_IMAGE_ADDRESS, VENDOR_BOOT_IMAGE_ADDRESS + VENDOR_BOOT_IMAGE_SIZE),
            (INIT_BOOT_IMAGE_ADDRESS, INIT_BOOT_IMAGE_ADDRESS + INIT_BOOT_IMAGE_SIZE),
            (RAMDISK_LOAD_ADDRESS, RAMDISK_LOAD_ADDRESS + RAMDISK_LOAD_SIZE),
            (BOOTCONFIG_LOAD_ADDRESS, BOOTCONFIG_LOAD_ADDRESS + BOOTCONFIG_LOAD_SIZE),
            (DTB_LOAD_ADDRESS, DTB_LOAD_ADDRESS + DTB_LOAD_SIZE),
        ];

        for (r1, r2) in memory_ranges.into_iter().tuple_combinations() {
            let overlap = is_overlap(r1, r2);
            if overlap {
                println!("Following pair overlap: ({}, {}) ({}, {})", r1.0, r1.1, r2.0, r2.1);
            }
            assert!(!overlap);
        }
    }
}
