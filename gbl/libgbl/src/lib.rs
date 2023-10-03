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

// TODO state machine?

//! # Generic Boot Loader (gbl) Library
//!
//! TODO: documentation.
//!
//! The intended users of this library are firmware, bootloader, and bring-up teams at OEMs and SOC Vendors

// This code is intended for use in bootloaders that typically will not support
// the Rust standard library
#![cfg_attr(not(any(test, android_dylib)), no_std)]
// TODO(sergiip) return warning for unused partitions
#![allow(unused_variables, dead_code)]
// TODO(sergiip) Adding ZBI library usage to check dependencies
extern crate zbi;

use core::fmt::{Debug, Display, Formatter};
use lazy_static::lazy_static;
use spin::Mutex;

pub mod boot_mode;
pub mod boot_reason;
pub mod digest;
pub mod error;
pub mod ops;

pub use boot_mode::BootMode;
pub use boot_reason::KnownBootReason;
pub use digest::{Context, Digest, SwContext, SwDigest};
pub use error::{Error, Result};
pub use ops::{DefaultGblOps, GblOps};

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

/// Create Boot Image from AvbDescriptor if possible
pub fn get_boot_image(avb_descriptor: &mut AvbDescriptor) -> Option<BootImage> {
    // TODO check if avb descriptor is for boot image
    // if avb_descriptor.partition_type == "boot" {
    if true {
        // SAFETY: Creating slice from address/size used to load partition to memory
        Some(BootImage(unsafe {
            core::slice::from_raw_parts_mut(avb_descriptor.address as *mut u8, avb_descriptor.size)
        }))
    } else {
        None
    }
}

/// Create Vendor Boot Image from AvbDescriptor if possible
pub fn get_vendor_boot_image(avb_descriptor: &mut AvbDescriptor) -> Option<VendorBootImage> {
    // TODO check if avb descriptor is for vendor boot image
    // if avb_descriptor.partition_type == "vendoor_boot" {
    if true {
        // SAFETY: Creating slice from address/size used to load partition to memory
        Some(VendorBootImage(unsafe {
            core::slice::from_raw_parts_mut(avb_descriptor.address as *mut u8, avb_descriptor.size)
        }))
    } else {
        None
    }
}

/// Create Init Boot Image from AvbDescriptor if possible
pub fn get_init_boot_image(avb_descriptor: &mut AvbDescriptor) -> Option<InitBootImage> {
    // TODO check if avb descriptor is for init boot image
    // if avb_descriptor.partition_type == "init_boot" {
    if true {
        // SAFETY: Creating slice from address/size used to load partition to memory
        Some(InitBootImage(unsafe {
            core::slice::from_raw_parts_mut(avb_descriptor.address as *mut u8, avb_descriptor.size)
        }))
    } else {
        None
    }
}

/// Create Kernel Image from AvbDescriptor if possible
pub fn get_kernel_image(avb_descriptor: &mut AvbDescriptor) -> Option<KernelImage> {
    // TODO check if avb descriptor is for kernel
    // if avb_descriptor.partition_type == "kernel" {
    if true {
        // SAFETY: Creating slice from address/size used to load partition to memory
        Some(KernelImage(unsafe {
            core::slice::from_raw_parts_mut(avb_descriptor.address as *mut u8, avb_descriptor.size)
        }))
    } else {
        None
    }
}

/// Create separate image types from [AvbDescriptor]
pub fn get_images(
    avb_descriptors: &mut [AvbDescriptor],
) -> (Option<BootImage>, Option<InitBootImage>, Option<VendorBootImage>) {
    let mut boot_image: Option<BootImage> = None;
    let mut init_boot_image: Option<InitBootImage> = None;
    let mut vendor_boot_image: Option<VendorBootImage> = None;
    for desc in avb_descriptors {
        match desc.partition_type {
            0 => boot_image = get_boot_image(desc),
            1 => init_boot_image = get_init_boot_image(desc),
            2 => vendor_boot_image = get_vendor_boot_image(desc),
            _ => (),
        }
    }
    (boot_image, init_boot_image, vendor_boot_image)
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

// TODO(sergiip) helper function that would track slices don't overlap
// [core::slice::from_raw_parts_mut] is not stable for `const` so we have to use `lazy_static` for
// initialization of constants.
unsafe fn mutex_buffer(address: usize, size: usize) -> Mutex<&'static mut [u8]> {
    // SAFETY: user should make sure that multiple function user doesn't use overlaping ranges.
    // And (addr, size) pair is safe to convert to slice.
    Mutex::new(unsafe { core::slice::from_raw_parts_mut(address as *mut u8, size) })
}

lazy_static! {
    // SAFETY: `test_default_memory_regions()' tests that slices don't overlap
    static ref BOOT_IMAGE: Mutex<&'static mut[u8]> = unsafe { mutex_buffer(0x1000_0000, 0x1000_0000) };
    // SAFETY: `test_default_memory_regions()' tests that slices don't overlap
    static ref KERNEL_IMAGE: Mutex<&'static mut[u8]> = unsafe { mutex_buffer(0x8020_0000, 0x0100_0000) };
    // SAFETY: `test_default_memory_regions()' tests that slices don't overlap
    static ref VENDOR_BOOT_IMAGE: Mutex<&'static mut[u8]> = unsafe { mutex_buffer(0x3000_0000, 0x1000_0000) };
    // SAFETY: `test_default_memory_regions()' tests that slices don't overlap
    static ref INIT_BOOT_IMAGE: Mutex<&'static mut[u8]> = unsafe { mutex_buffer(0x4000_0000, 0x1000_0000) };
    // SAFETY: `test_default_memory_regions()' tests that slices don't overlap
    static ref RAMDISK: Mutex<&'static mut[u8]> = unsafe { mutex_buffer(0x8420_0000, 0x0100_0000) };
    // SAFETY: `test_default_memory_regions()' tests that slices don't overlap
    static ref BOOTCONFIG: Mutex<&'static mut[u8]> = unsafe { mutex_buffer(0x6000_0000, 0x1000_0000) };
    // SAFETY: `test_default_memory_regions()' tests that slices don't overlap
    static ref DTB: Mutex<&'static mut[u8]> = unsafe { mutex_buffer(0x8000_0000, 0x0010_0000) };
}

#[derive(Debug)]
/// GBL object that provides implementation of helpers for boot process.
pub struct Gbl<'a, D, C> {
    ops: &'a mut dyn GblOps<D, C>,
    image_verification: bool,
}

impl<'a, D, C> Gbl<'a, D, C>
where
    D: Digest,
    C: Context<D>,
{
    fn new<'b>(ops: &'b mut impl GblOps<D, C>) -> Gbl<'a, D, C>
    where
        'b: 'a,
    {
        Gbl { ops, image_verification: true }
    }

    fn new_no_verification<'b>(ops: &'b mut impl GblOps<D, C>) -> Gbl<'a, D, C>
    where
        'b: 'a,
    {
        Gbl { ops, image_verification: false }
    }
}

impl<'a, D, C> Gbl<'a, D, C>
where
    D: Digest,
    C: Context<D>,
{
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
    ///   * `vendor_boot_image` - Buffer that contains (Verified) Vendor Boot Image
    ///   * `init_boot_image` - Buffer that contains (Verified) Init Boot Image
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
        vendor_boot_image: &VendorBootImage,
        init_boot_image: &InitBootImage,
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

        let mut boot_mode = self.get_boot_mode()?;
        self.reset_boot_mode()?;

        // Handle fastboot mode
        if boot_mode == BootMode::Bootloader {
            let res = self.ops.do_fastboot();
            match res {
                // After `fastboot continue` we need to requery mode and continue usual process.
                Ok(_) => {
                    boot_mode = self.get_boot_mode()?;
                }
                // Fastboot is not available so we try continue
                Err(Error::NotImplemented) => (),
                // Fail on any other error
                Err(e) => return Err(e),
            }
        }

        let mut boot_image_buffer = BOOT_IMAGE.lock();
        let mut vendor_boot_image_buffer = VENDOR_BOOT_IMAGE.lock();
        let mut init_boot_image_buffer = INIT_BOOT_IMAGE.lock();
        let boot_slot = self.get_boot_slot()?;
        let avb_descriptors = self.load_and_verify_image(
            partitions,
            AvbVerificationFlags(0),
            Some(&boot_slot),
            Some(&[
                &mut boot_image_buffer,
                &mut vendor_boot_image_buffer,
                &mut init_boot_image_buffer,
            ]),
        )?;

        let (boot_image, init_boot_image, vendor_boot_image) = get_images(avb_descriptors);
        // TODO add default values
        let boot_image = boot_image.ok_or(Error::MissingImage)?;
        let vendor_boot_image = vendor_boot_image.ok_or(Error::MissingImage)?;
        let init_boot_image = init_boot_image.ok_or(Error::MissingImage)?;

        let info_struct = self.unpack_boot_image(&boot_image, &boot_mode, Some(&boot_slot))?;

        let mut kernel_load_buffer = KERNEL_IMAGE.lock();
        let kernel_image = self.kernel_load(&info_struct, boot_image, &mut kernel_load_buffer)?;

        let mut ramdisk_load_buffer = RAMDISK.lock();
        let mut bootconfig_load_buffer = BOOTCONFIG.lock();
        let cmd_line = self.ramdisk_bootconfig_load(
            &info_struct,
            &vendor_boot_image,
            &init_boot_image,
            &mut ramdisk_load_buffer,
            &mut bootconfig_load_buffer,
        )?;

        self.dtb_update_and_load(&info_struct, vendor_boot_image)?;

        let mut dtb_load_buffer = DTB.lock();
        // TODO(sergiip) need to check if we can return Dtb and Ramdisk from other functions (like ramdisk_bootconfig_load)
        let dtb = Dtb(&mut dtb_load_buffer);
        let ramdisk = Ramdisk(&mut ramdisk_load_buffer);
        self.kernel_jump(kernel_image, ramdisk, dtb)
    }
}

impl<'a> Default for Gbl<'a, SwDigest, SwContext> {
    fn default() -> Self {
        Self { ops: DefaultGblOps::new(), image_verification: true }
    }
}

#[cfg(test)]
mod tests {
    extern crate itertools;

    use super::*;
    use itertools::Itertools;

    pub fn get_end(buf: &[u8]) -> Option<*const u8> {
        Some((buf.as_ptr() as usize).checked_add(buf.len())? as *const u8)
    }

    // Check if ranges overlap
    // Range is in form of [lower, upper)
    fn is_overlap(a: &[u8], b: &[u8]) -> bool {
        !((get_end(b).unwrap() <= a.as_ptr()) || (get_end(a).unwrap() <= b.as_ptr()))
    }

    #[test]
    fn test_default_memory_regions() {
        let memory_ranges = [
            &BOOT_IMAGE.lock(),
            &KERNEL_IMAGE.lock(),
            &VENDOR_BOOT_IMAGE.lock(),
            &INIT_BOOT_IMAGE.lock(),
            &RAMDISK.lock(),
            &BOOTCONFIG.lock(),
            &DTB.lock(),
        ];

        for (r1, r2) in memory_ranges.into_iter().tuple_combinations() {
            let overlap = is_overlap(r1, r2);
            assert!(
                !overlap,
                "Following pair overlap: ({}..{}), ({}..{})",
                r1.as_ptr() as usize,
                get_end(r1).unwrap() as usize,
                r2.as_ptr() as usize,
                get_end(r2).unwrap() as usize
            );
        }
    }
}
