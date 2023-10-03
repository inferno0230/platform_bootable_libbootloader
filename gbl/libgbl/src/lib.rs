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
#[cfg(feature = "alloc")]
extern crate alloc;
extern crate zbi;

use core::fmt::{Debug, Display, Formatter};

pub mod boot_mode;
pub mod boot_reason;
pub mod error;
pub mod ops;

pub use crate::boot_mode::AndroidBootMode;
pub use crate::boot_reason::AndroidKnownBootReason;
pub use crate::error::{GblError, GblResult};
pub use crate::ops::GblOps;

pub use crate::ops::DEFAULT_OPS;

// TODO(sergiip) Replace placeholders with actual structures: https://r.android.com/2721974, etc
/// TODO(sergiip) placeholder type
pub struct Partition {}
/// TODO(sergiip) placeholder type
pub struct InfoStruct {}
/// TODO(sergiip) placeholder type
pub struct AvbDescriptor {} // should be in bindgen from external/avb/libavb/avb_descriptor.h
/// TODO(sergiip) placeholder type
pub struct AvbVerificationFlags(u32); // AvbVBMetaImageFlags from external/avb/libavb/avb_vbmeta_image.h
/// TODO(sergiip) placeholder type
type MemoryRegion<'a> = &'a mut [u8];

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
            BootSlot::A => "_a",
            BootSlot::B => "_b",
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
    ops: &'a dyn GblOps,
}

impl<'a> Gbl<'a> {
    fn new() -> Gbl<'a> {
        Gbl { ops: &DEFAULT_OPS }
    }

    fn new_with_callbacks<'b>(ops: &'b impl GblOps) -> Gbl<'a>
    where
        'b: 'a,
    {
        Gbl { ops }
    }
}

impl<'a> Gbl<'a> {
    /// Get Android Boot Mode
    ///
    /// # Returns
    ///
    /// * `Ok(())` - on success
    /// * `Err(GblError)` - on failure
    pub fn get_android_boot_mode(&self) -> GblResult<AndroidBootMode> {
        unimplemented!();
    }

    /// Reset Android Boot Mode (strictly reset generic android struct - not vendor specific)
    ///
    /// # Returns
    ///
    /// * `Ok(())` - on success
    /// * `Err(GblError)` - on failure
    pub fn reset_android_boot_mode(&mut self) -> GblResult<()> {
        unimplemented!();
    }

    /// Get Android Boot Slot
    ///
    /// # Returns
    ///
    /// * `Ok(&str)` - Slot Suffix as string “_a”, “_b”
    /// * `Err(GblError)` - on failure
    pub fn get_android_boot_slot(&self) -> GblResult<BootSlot> {
        // TODO(sergiip) can return value be enumeration?
        unimplemented!();
    }

    /// Android Verify + Load Image Into memory
    ///
    /// Load from disk, validate with AVB
    ///
    /// # Arguments
    ///   * `partitions` - Partitions to verify
    ///   * `avb_verification_flags` - AVB verification flags/options
    ///   * `boot_slot` - Optional Boot Slot
    ///   * `load_addresses` - Optional slice of desired image load addresses
    ///
    /// # Returns
    ///
    /// * `Ok(&[avb_descriptor])` - Array of AVB Descriptors - AVB return codes, partition name, image load address, image size, AVB Footer contents (version details, etc.)
    /// * `Err(GblError)` - on failure
    //TODO(sergiip): avb descriptor slice to return type?
    //TODO(sergiip): lifetime for AvbDescriptor? maybe change to array?
    pub fn android_verify_load_image_to_ram<'b>(
        &self,
        partitions: &'b [Partition],
        avb_verification_flags: AvbVerificationFlags,
        boot_slot: Option<&BootSlot>,
        load_addresses: Option<&[MemoryRegion]>,
    ) -> GblResult<&'b [AvbDescriptor]>
    where
        'a: 'b,
    {
        // TODO(sergiip) can return value be enumeration?
        unimplemented!();
    }

    /// Android Info Load
    ///
    /// Unpack boot image in RAM
    ///
    /// # Arguments
    ///   * `boot_image_address` - Address of (Optionally Verified) Boot Image
    ///   * `android_boot_mode` - Android Boot Mode
    ///   * `boot_slot` - [Optional] Android Boot Slot
    ///
    /// # Returns
    ///
    /// * `Ok(InfoStruct)` - Info Struct (Concatenated kernel commandline - includes slot, bootconfig selection, normal_mode, Concatenated bootconfig) on success
    /// * `Err(GblError)` - on failure
    pub fn android_info_load(
        &self,
        boot_image_address: MemoryRegion,
        android_boot_mode: &AndroidBootMode,
        boot_slot: Option<&BootSlot>,
    ) -> GblResult<InfoStruct> {
        unimplemented!();
    }

    /// Android Kernel Load
    ///
    /// Prepare kernel in RAM for booting
    ///
    /// # Arguments
    ///   * `info` - Info Struct from Android Info Load
    ///   * `image_address` - Address of (Verified) Boot Image
    ///   * `load_address` - Kernel Load Address
    ///   * `max_size` - Kernel Max Size (in case of compression)
    ///
    /// # Returns
    ///
    /// * `Ok(())` - on success
    /// * `Err(GblError)` - on failure
    pub fn android_kernel_load(
        &self,
        info: &InfoStruct,
        image_address: MemoryRegion,
        load_address: MemoryRegion,
    ) -> GblResult<()> {
        unimplemented!();
    }

    /// Android Ramdisk + Bootconfig Load
    ///
    /// Android Kernel Load
    /// (Could break this into a RD and Bootconfig specific function each, TBD)
    /// Prepare ramdisk/bootconfig in RAM for booting
    ///
    /// # Arguments
    ///   * `info` - Info Struct from Android Info Load
    ///   * `vendor_boot_image_address` - Address of (Verified) Vendor Boot Image
    ///   * `init_boot_image_address` - Address of (Verified) Init Boot Image
    ///   * `ramdisk_load_address` - Ramdisk Load Address (not compressed)
    ///   * `bootconfig_load_address` - Bootconfig Load Address (not compressed). This bootconfig will have data added at the end to include bootloader specific options such as force_normal_boot and other other android specific details
    ///
    /// # Returns
    ///
    /// * `Ok(&str)` - on success returns Kernel command line
    /// * `Err(GblError)` - on failure
    //TODO(sergiip): what is kernel cmdline result? is it just string?do we allocate it here? We
    //need input buffer to print to since we are not no_std
    pub fn android_ramdisk_bootconfig_load(
        &self,
        info: &InfoStruct,
        vendor_boot_image_address: MemoryRegion,
        init_boot_image_address: MemoryRegion,
        ramdisk_load_address: MemoryRegion,
        bootconfig_load_address: MemoryRegion,
    ) -> GblResult<&'static str> {
        unimplemented!();
    }

    /// Android DTB Update And Load
    ///
    /// Prepare DTB in RAM for booting
    ///
    /// # Arguments
    ///   * `info` - Info Struct from Android Info Load
    ///   * `vendor_boot_image_address` - Address of (Verified) Vendor Boot Image
    ///
    /// # Returns
    ///
    /// * `Ok()` - on success
    /// * `Err(GblError)` - on failure
    pub fn android_dtb_update_and_load(
        &self,
        info: &InfoStruct,
        vendor_boot_image_address: MemoryRegion,
    ) -> GblResult<()> {
        unimplemented!();
    }

    /// Android Kernel Jump
    ///
    ///
    /// # Arguments
    ///   * `kernel_load_address` - Kernel Load Address
    ///   * `ramdisk_bootconfi_load_address` - Concatenated Ramdisk, (Bootconfig if present) Load Address
    ///   * `dtb_load_address` - DTB Load Address
    ///
    /// # Returns
    ///
    /// * doesn't return on success
    /// * `Err(GblError)` - on failure
    //TODO(sergiip): should load addresses be slices? so that we know their sizes?
    //need input buffer to print to since we are not no_std
    pub fn android_kernel_jump(
        &self,
        kernel_load_address: MemoryRegion,
        ramdisk_load_address: MemoryRegion,
        dtb_load_address: MemoryRegion,
    ) -> GblResult<()> {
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
    /// * `Err(GblError)` - on failure
    pub fn android_load_verify_boot(
        &mut self,
        partitions: &[Partition],
        avb_verification_flags: AvbVerificationFlags,
    ) -> GblResult<()> {
        // TODO use nevertype when it is stable https://github.com/serde-rs/serde/issues/812

        let boot_mode = self.get_android_boot_mode()?;
        self.reset_android_boot_mode()?;

        // TODO(sergiip) should fastboot be handled here?
        if boot_mode == AndroidBootMode::Bootloader {
            unimplemented!("Fastboot not implemented");
        }

        let boot_slot = self.get_android_boot_slot()?;
        let avb_descriptors = self.android_verify_load_image_to_ram(
            partitions,
            AvbVerificationFlags(0),
            Some(&boot_slot),
            None,
        )?;

        let boot_image_address =
            // SAFETY: This is example of address to use for memory region
            unsafe { core::slice::from_raw_parts_mut(BOOT_IMAGE_ADDRESS as *mut u8, BOOT_IMAGE_SIZE) };
        let info_struct =
            self.android_info_load(boot_image_address, &boot_mode, Some(&boot_slot))?;

        let kernel_load_address =
            // SAFETY: This is example of address to use for memory region
            unsafe { core::slice::from_raw_parts_mut(KERNEL_LOAD_ADDRESS as *mut u8, KERNEL_LOAD_SIZE) };
        self.android_kernel_load(&info_struct, boot_image_address, kernel_load_address)?;

        let vendor_boot_image_address =
            // SAFETY: This is example of address to use for memory region
            unsafe { core::slice::from_raw_parts_mut(VENDOR_BOOT_IMAGE_ADDRESS as *mut u8, VENDOR_BOOT_IMAGE_SIZE) };
        let init_boot_image_address =
            // SAFETY: This is example of address to use for memory region
            unsafe { core::slice::from_raw_parts_mut(INIT_BOOT_IMAGE_ADDRESS as *mut u8, INIT_BOOT_IMAGE_SIZE) };
        let ramdisk_load_address =
            // SAFETY: This is example of address to use for memory region
            unsafe { core::slice::from_raw_parts_mut(RAMDISK_LOAD_ADDRESS as *mut u8, RAMDISK_LOAD_SIZE) };
        let bootconfig_load_address =
            // SAFETY: This is example of address to use for memory region
            unsafe { core::slice::from_raw_parts_mut(BOOTCONFIG_LOAD_ADDRESS as *mut u8, BOOTCONFIG_LOAD_SIZE) };
        let cmd_line = self.android_ramdisk_bootconfig_load(
            &info_struct,
            vendor_boot_image_address,
            init_boot_image_address,
            ramdisk_load_address,
            bootconfig_load_address,
        )?;

        self.android_dtb_update_and_load(&info_struct, vendor_boot_image_address)?;

        // TODO(sergiip) is this same as vendor_boot_image_address used in android_dtb_update_and_load()?
        let dtb_load_address =
            // SAFETY: This is example of address to use for memory region
            unsafe { core::slice::from_raw_parts_mut(DTB_LOAD_ADDRESS as *mut u8, DTB_LOAD_SIZE) };
        self.android_kernel_jump(kernel_load_address, ramdisk_load_address, dtb_load_address)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Check if ranges overlap
    // Range is in form of [lower, upper)
    fn is_overlap((a_lower, a_upper): (usize, usize), (b_lower, b_upper): (usize, usize)) -> bool {
        !((b_upper <= a_lower) || (a_upper <= b_lower))
    }

    #[test]
    fn test_default_memory_regions() {
        let memory_ranges = [
            (BOOT_IMAGE_ADDRESS, BOOT_IMAGE_ADDRESS + BOOT_IMAGE_SIZE),
            (KERNEL_LOAD_ADDRESS, KERNEL_LOAD_ADDRESS + KERNEL_LOAD_SIZE),
            (
                VENDOR_BOOT_IMAGE_ADDRESS,
                VENDOR_BOOT_IMAGE_ADDRESS + VENDOR_BOOT_IMAGE_SIZE,
            ),
            (
                INIT_BOOT_IMAGE_ADDRESS,
                INIT_BOOT_IMAGE_ADDRESS + INIT_BOOT_IMAGE_SIZE,
            ),
            (
                RAMDISK_LOAD_ADDRESS,
                RAMDISK_LOAD_ADDRESS + RAMDISK_LOAD_SIZE,
            ),
            (
                BOOTCONFIG_LOAD_ADDRESS,
                BOOTCONFIG_LOAD_ADDRESS + BOOTCONFIG_LOAD_SIZE,
            ),
            (DTB_LOAD_ADDRESS, DTB_LOAD_ADDRESS + DTB_LOAD_SIZE),
        ];

        for i in 0..memory_ranges.len() {
            for j in (i + 1)..memory_ranges.len() {
                println!("({i}, {j})");
                assert!(!is_overlap(memory_ranges[i], memory_ranges[j]));
            }
        }
    }
}
