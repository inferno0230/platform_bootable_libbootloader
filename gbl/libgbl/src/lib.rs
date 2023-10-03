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
// Adding ZBI library usage to check dependencies
extern crate zbi;

use core::fmt::{Debug, Display, Formatter};

/// Placeholder code to get a build rule and tests in place.
pub fn foo() -> u32 {
    42
}

/// Placeholder code to check `zbi` lib dependencies.
pub fn bar() -> usize {
    zbi::ZBI_ALIGNMENT_USIZE
}

// TODO(sergiip) ↓↓↓↓↓↓↓↓↓↓↓↓↓↓ Structures ↓↓↓↓↓↓↓↓↓↓↓↓↓↓
type GblResult<T> = Result<T, GblError>;

#[derive(Debug, PartialEq)]
/// Error values that can be returned by function in this library
pub enum GblError {
    /// Generic error
    Error,
}

// Unfortunately thiserror is not available in `no_std` world.
// Thus `Display` implementation is required.
impl Display for GblError {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        let str = match self {
            GblError::Error => "Generic error",
        };
        write!(f, "{str}")
    }
}

// TODO(sergiip) Replace placeholders with actual structures: https://r.android.com/2721974, etc
pub struct Partition {}
pub struct InfoStruct {}
pub struct AvbDescriptor {}

#[derive(Debug, PartialEq)]
#[repr(u32)]
pub enum BootSlot {
    A = 0,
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

#[derive(Debug, PartialEq)]
pub enum AndroidBootMode {
    NORMAL,
    RECOVERY,
    BOOTLOADER,
    QUIESCENT,
}

#[derive(Debug, PartialEq, Default)]
pub struct Gbl {}

impl Gbl {
    fn new() -> Gbl {
        Default::default()
    }
    // TODO add constructor with callbacks
    // fn new_with_callbacks(callbacks...) -> Gbl {...}
}
// TODO(sergiip) ↑↑↑↑↑↑↑↑↑↑↑↑↑↑ Structures ↑↑↑↑↑↑↑↑↑↑↑↑↑↑

// TODO(sergiip) ↓↓↓↓↓↓↓↓↓↓↓↓↓↓ Device callbacks API ↓↓↓↓↓↓↓↓↓↓↓↓↓↓
// depends on AVB implementation?
//
// https://stackoverflow.com/questions/41081240/idiomatic-callbacks-in-rust
// should we use traits for this? or optional/box FnMut?
//
// TODO(sergiip) ↑↑↑↑↑↑↑↑↑↑↑↑↑↑ Device callbacks API ↑↑↑↑↑↑↑↑↑↑↑↑↑↑

// TODO(sergiip) ↓↓↓↓↓↓↓↓↓↓↓↓↓↓ API ↓↓↓↓↓↓↓↓↓↓↓↓↓↓
// approach 1: just C style functions
// next: OOP
// next: fixed order inforcing (internal state machine)?
impl Gbl {
    /// Get Android Boot Mode
    ///
    /// # Returns
    ///
    /// * `Ok(())` - on success
    /// * `Err(GblError)` - on failure
    pub fn get_android_boot_mode() -> GblResult<AndroidBootMode> {
        unimplemented!();
    }

    /// Reset Android Boot Mode (strictly reset generic android struct - not vendor specific)
    ///
    /// # Returns
    ///
    /// * `Ok(())` - on success
    /// * `Err(GblError)` - on failure
    pub fn reset_android_boot_mode() -> GblResult<()> {
        unimplemented!();
    }

    /// Get Android Boot Slot
    ///
    /// # Returns
    ///
    /// * `Ok(&str)` - Slot Suffix as string “_a”, “_b”
    /// * `Err(GblError)` - on failure
    pub fn get_android_boot_slot() -> GblResult<&'static str> {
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
    //TODO(sergiip): avb_verification_flags type?
    //TODO(sergiip): boot slot type?
    //TODO(sergiip): should load addresses be slices? so that we know their sizes?
    //TODO(sergiip): lifetime for AvbDescriptor? maybe change to array?
    pub fn android_verify_load_image_to_ram<'a>(
        partitions: &'a [Partition],
        avb_verification_flags: u32,
        boot_slot: Option<BootSlot>,
        load_addresses: Option<&[usize]>,
    ) -> GblResult<&'a [AvbDescriptor]> {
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
    //TODO(sergiip): boot slot type?
    //TODO(sergiip): should load addresses be slices? so that we know their sizes?
    pub fn android_info_load(
        boot_image_address: usize, // TODO(sergiip) can this be &[u8]?
        android_boot_mode: &AndroidBootMode,
        boot_slot: Option<BootSlot>,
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
    //TODO(sergiip): is InfoStruct defined somewhere?
    //TODO(sergiip): should load addresses be slices? so that we know their sizes?
    pub fn android_kernel_load(
        info: InfoStruct,
        image_address: usize, // TODO(sergiip) can this be &[u8]?
        load_address: usize,  // TODO(sergiip) can this be &[u8]? If yes `max_size` is not needed
        max_size: usize,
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
    /// * `Ok(&str)` - on success returns Kernel commandline
    /// * `Err(GblError)` - on failure
    //TODO(sergiip): is InfoStruct defined somewhere?
    //TODO(sergiip): should load addresses be slices? so that we know their sizes?
    //TODO(sergiip): what is kernel cmdline result? is it just string?do we allocate it here? We
    //need input buffer to print to since we are not no_std
    pub fn android_ramdisk_bootconfig_load(
        info: InfoStruct,
        vendor_boot_image_address: usize, // TODO(sergiip) can this be &[u8]?
        init_boot_image_address: usize,   // TODO(sergiip) can this be &[u8]?
        ramdisk_load_address: usize,      // TODO(sergiip) can this be &[u8]?
        bootconfig_load_address: usize,   // TODO(sergiip) can this be &[u8]?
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
    //TODO(sergiip): is InfoStruct defined somewhere?
    //TODO(sergiip): should load addresses be slices? so that we know their sizes?
    //need input buffer to print to since we are not no_std
    pub fn android_dtb_update_and_load(
        info: InfoStruct,
        vendor_boot_image_address: usize, // TODO(sergiip) can this be &[u8]?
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
        kernel_load_address: usize,  // TODO(sergiip) can this be &[u8]?
        ramdisk_load_address: usize, // TODO(sergiip) can this be &[u8]?
        dtb_load_address: usize,     // TODO(sergiip) can this be &[u8]?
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
    //TODO(sergiip): avb_verification_flags type?
    pub fn android_load_verify_boot(
        partitions: &[Partition],
        avb_verification_flags: u32,
    ) -> GblResult<()> {
        // TODO use nevertype when it is stable https://github.com/serde-rs/serde/issues/812
        unimplemented!();
    }
}
// TODO(sergiip) ↑↑↑↑↑↑↑↑↑↑↑↑↑↑ API ↑↑↑↑↑↑↑↑↑↑↑↑↑↑

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_foo() {
        assert_eq!(foo(), 42);
    }

    #[test]
    fn test_bar() {
        assert_eq!(bar(), 8);
    }
}
