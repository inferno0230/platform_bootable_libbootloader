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

// TODO split in separate files
// TODO test different approach to Ops passing (e.g. as trait for GBL)
// TODO state machine?
// TODO clear foo-bar + tests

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
extern crate avb;
extern crate zbi;

#[cfg(feature = "alloc")]
use alloc::ffi::CString;

use avb::{IoError, Ops};
use core::{
    ffi::CStr,
    fmt::{Debug, Display, Formatter},
};

// TODO(sergiip) use result type from `avb` when it is stable and public
type AvbResult<T> = core::result::Result<T, IoError>;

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

#[derive(Debug)]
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

// TODO(sergiip) find full list
// Looks like we need only compliant items from map: system/core/bootstat/bootstat.cpp kBootReasonMap
// It might be required to assemble this type in format: <reason>,<sub_reason>,<detil>,...
// Bootloaders must provide a kernel set or a blunt set reason, and are strongly encouraged to provide a subreason if it can be determined. For example, a power key long press that may or may not have ramoops backup would have the boot reason "reboot,longkey".
/* good reasons from kBootReasonMap
{"reboot,[empty]", kEmptyBootReason},
{"recovery", 3},
{"reboot", 4},
{"kernel_panic", 7},
{"watchdog", 40},
{"shutdown,", 45},  // Trailing comma is intentional. Do NOT use.
{"shutdown,userrequested", 46},
{"reboot,bootloader", 47},
{"reboot,cold", 48},
{"reboot,recovery", 49},
{"kernel_panic,sysrq", 52},
{"kernel_panic,null", 53},
{"kernel_panic,bug", 54},
{"bootloader", 55},
{"cold", 56},
{"hard", 57},
{"warm", 58},
{"reboot,kernel_power_off_charging__reboot_system", 59},  // Can not happen
{"shutdown,thermal", 61},
{"shutdown,battery", 62},
{"reboot,ota", 63},
{"reboot,factory_reset", 64},
{"reboot,", 65},
{"reboot,shell", 66},
{"reboot,adb", 67},
{"reboot,userrequested", 68},
{"shutdown,container", 69},  // Host OS asking Android Container to shutdown
{"cold,powerkey", 70},
{"warm,s3_wakeup", 71},
{"hard,hw_reset", 72},
{"shutdown,suspend", 73},    // Suspend to RAM
{"shutdown,hibernate", 74},  // Suspend to DISK
{"reboot,by_key", 84},
{"reboot,longkey", 85},
{"reboot,2sec", 86},  // Deprecate in two years, replaced with cold,rtc,2sec
{"shutdown,thermal,battery", 87},
{"reboot,its_just_so_hard", 88},  // produced by boot_reason_test
{"reboot,rescueparty", 90},
{"reboot,powerloss", 119},
{"reboot,undervoltage", 120},
{"cold,charger", 148},
{"cold,rtc", 149},
{"cold,rtc,2sec", 150},   // Mediatek
{"reboot,tool", 151},     // Mediatek
{"reboot,wdt", 152},      // Mediatek
{"reboot,unknown", 153},  // Mediatek
{"kernel_panic,audit", 154},
{"kernel_panic,atomic", 155},
{"kernel_panic,hung", 156},
{"kernel_panic,hung,rcu", 157},
{"kernel_panic,init", 158},
{"kernel_panic,oom", 159},
{"kernel_panic,stack", 160},
{"kernel_panic,sysrq,livelock,alarm", 161},   // llkd
{"kernel_panic,sysrq,livelock,driver", 162},  // llkd
{"kernel_panic,sysrq,livelock,zombie", 163},  // llkd
{"kernel_panic,modem", 164},
{"kernel_panic,adsp", 165},
{"kernel_panic,dsps", 166},
{"kernel_panic,wcnss", 167},
{"kernel_panic,_sde_encoder_phys_cmd_handle_ppdone_timeout", 168},
{"recovery,quiescent", 169},
{"reboot,quiescent", 170},
{"reboot,rtc", 171},
{"reboot,dm-verity_device_corrupted", 172},
{"reboot,dm-verity_enforcing", 173},
{"reboot,keys_clear", 174},
{"reboot,pmic_off_fault,.*", 175},
{"reboot,pmic_off_s3rst,.*", 176},
{"reboot,pmic_off_other,.*", 177},
{"reboot,userrequested,fastboot", 178},
{"reboot,userrequested,recovery", 179},
{"reboot,userrequested,recovery,ui", 180},
{"shutdown,userrequested,fastboot", 181},
{"shutdown,userrequested,recovery", 182},
{"reboot,unknown[0-9]*", 183},
{"reboot,longkey,.*", 184},
{"reboot,boringssl-self-check-failed", 185},
{"reboot,userspace_failed,shutdown_aborted", 186},
{"reboot,userspace_failed,watchdog_triggered", 187},
{"reboot,userspace_failed,watchdog_fork", 188},
{"reboot,userspace_failed,*", 189},
{"reboot,mount_userdata_failed", 190},
{"reboot,forcedsilent", 191},
{"reboot,forcednonsilent", 192},
{"reboot,thermal,tj", 193},
{"reboot,emergency", 194},
{"reboot,factory", 195},
{"reboot,fastboot", 196},
{"reboot,gsa,hard", 197},
{"reboot,gsa,soft", 198},
{"reboot,master_dc,fault_n", 199},
{"reboot,master_dc,reset", 200},
{"reboot,ocp", 201},
{"reboot,pin", 202},
{"reboot,rom_recovery", 203},
{"reboot,uvlo", 204},
{"reboot,uvlo,pmic,if", 205},
{"reboot,uvlo,pmic,main", 206},
{"reboot,uvlo,pmic,sub", 207},
{"reboot,warm", 208},
{"watchdog,aoc", 209},
{"watchdog,apc", 210},
{"watchdog,apc,bl,debug,early", 211},
{"watchdog,apc,bl,early", 212},
{"watchdog,apc,early", 213},
{"watchdog,apm", 214},
{"watchdog,gsa,hard", 215},
{"watchdog,gsa,soft", 216},
{"watchdog,pmucal", 217},
{"reboot,early,bl", 218},
{"watchdog,apc,gsa,crashed", 219},
{"watchdog,apc,bl31,crashed", 220},
{"watchdog,apc,pbl,crashed", 221},
{"reboot,memory_protect,hyp", 222},
{"reboot,tsd,pmic,main", 223},
{"reboot,tsd,pmic,sub", 224},
{"reboot,ocp,pmic,main", 225},
{"reboot,ocp,pmic,sub", 226},
{"reboot,sys_ldo_ok,pmic,main", 227},
{"reboot,sys_ldo_ok,pmic,sub", 228},
{"reboot,smpl_timeout,pmic,main", 229},
{"reboot,ota,.*", 230},
{"reboot,periodic,.*", 231},
*/

#[derive(Debug, PartialEq)]
/// Android Boot mode
///
/// This is subset of compliant tems from map: system/core/bootstat/bootstat.cpp kBootReasonMap
// Underlying format is <reason>,<sub_reason>,<detil>,...
pub enum AndroidBootMode {
    /// Normal system start
    Normal,
    /// Recovery mode
    Recovery,
    /// Request to boot into bootloader mode staying in CMD-line or fastboot mode.
    Bootloader,
    // TODO(sergiip) need full list of supported modes
    // Quiescent,
}

#[derive(Debug, PartialEq)]
/// Android boot reasons that could be used in [AndroidBootMode]
pub enum AndroidKnownBootReason {
    // kernel
    /// Watchdog
    Watchdog,
    /// Kerner panic
    KernelPanic,
    // strong
    /// Recovery
    Recovery,
    /// Bootloader
    Bootloader,
    // blunt
    /// Generally indicates a full reset of all devices, including memory
    Cold,
    /// Generally indicates the hardware has its state reset and ramoops should retain persistent content
    Hard,
    /// Generally indicates the memory and the devices retain some state, and the ramoops (see pstore driver in kernel) backing store contains persistent content
    Warm,
    // super blunt
    /// Shutdown
    Shutdown,
    /// Generally means the ramoops state is unknown and the hardware state is unknown. This value
    /// is a catchall as the cold, hard, and warm values provide clues as to the depth of the reset
    /// for the device
    Reboot,
}

impl Display for AndroidKnownBootReason {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        let str = match self {
            // kernel
            AndroidKnownBootReason::Watchdog => "watchdog",
            AndroidKnownBootReason::KernelPanic => "kernel_panic",
            // strong
            AndroidKnownBootReason::Recovery => "recovery",
            AndroidKnownBootReason::Bootloader => "bootloader",
            // blunt
            AndroidKnownBootReason::Cold => "cold",
            AndroidKnownBootReason::Hard => "hard",
            AndroidKnownBootReason::Warm => "warm",
            // super blunt
            AndroidKnownBootReason::Shutdown => "shutdown",
            AndroidKnownBootReason::Reboot => "reboot",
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
// TODO(sergiip) ↑↑↑↑↑↑↑↑↑↑↑↑↑↑ Structures ↑↑↑↑↑↑↑↑↑↑↑↑↑↑

// TODO(sergiip) ↓↓↓↓↓↓↓↓↓↓↓↓↓↓ Device callbacks API ↓↓↓↓↓↓↓↓↓↓↓↓↓↓
// https://stackoverflow.com/questions/41081240/idiomatic-callbacks-in-rust
// should we use traits for this? or optional/box FnMut?
//
/* TODO needed callbacks:
missing:
- validate_public_key_for_partition: None,
- sha calc
- key management => atx extension in callback =>  atx_ops: ptr::null_mut(), // TODO: support optional ATX.
*/
// trait Ops {} // Ops trait from AVB library, TODO(sergiip) add proper dependency.
trait GblOps: Ops + Debug {
    fn gbl_extra_action(&mut self) -> GblResult<()>;

    #[cfg(feature = "alloc")]
    fn gbl_alloc_extra_action(&mut self, s: &str) -> GblResult<()>;
}

/// Default [GblOps] implementation that returns errors and does nothing.
#[derive(Debug)]
struct DefaultGblOps {}
impl Ops for DefaultGblOps {
    fn validate_vbmeta_public_key(
        &mut self,
        public_key: &[u8],
        public_key_metadata: Option<&[u8]>,
    ) -> AvbResult<bool> {
        Err(IoError::NotImplemented)
    }

    fn read_from_partition(
        &mut self,
        partition: &CStr,
        offset: i64,
        buffer: &mut [u8],
    ) -> AvbResult<usize> {
        Err(IoError::NotImplemented)
    }
}
impl GblOps for DefaultGblOps {
    fn gbl_extra_action(&mut self) -> GblResult<()> {
        Err(GblError::Error)
    }

    #[cfg(feature = "alloc")]
    fn gbl_alloc_extra_action(&mut self, s: &str) -> GblResult<()> {
        let _c_string = CString::new(s);
        Err(GblError::Error)
    }
}
static DEFAULT_OPS: DefaultGblOps = DefaultGblOps {};
// TODO(sergiip) ↑↑↑↑↑↑↑↑↑↑↑↑↑↑ Device callbacks API ↑↑↑↑↑↑↑↑↑↑↑↑↑↑

// TODO(sergiip) ↓↓↓↓↓↓↓↓↓↓↓↓↓↓ API ↓↓↓↓↓↓↓↓↓↓↓↓↓↓
// next: fixed order inforcing (internal state machine)?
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
