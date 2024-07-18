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

use core::ffi::CStr;
use core::fmt::Write;
use core::mem::size_of;
use core::slice;
use core::str;

use efi::defs::EfiGuid;
use efi::{efi_print, efi_println, EfiEntry};

use alloc::string::String;
use alloc::vec::Vec;

use avb::SlotVerifyData;

use fdt::{Fdt, FdtHeader};

use crate::efi_blocks::EfiMultiBlockDevices;

use bootconfig::BootConfigBuilder;

use crate::error::{EfiAppError, GblEfiError, Result};
use crate::utils::{aligned_subslice, usize_add};

const QCOM_TOKEN_SPACE_GUID: EfiGuid =
    EfiGuid::new(0x882f8c2b, 0x9646, 0x435f, [0x8d, 0xe5, 0xf2, 0x08, 0xff, 0x80, 0xc1, 0xbd]);

fn offset_to_u8_buffer(start_address: usize, len: usize) -> &'static mut [u8] {
    unsafe {
        // Create a raw pointer to the offset
        let ptr = start_address as *mut u8;
        // Create a slice from the raw pointer and the length
        slice::from_raw_parts_mut(ptr, len)
    }
}

/// QUALCOMM:
/// Required to set keymaster boot state
///
/// QcomModulePkg/Library/avb/VerifiedBoot.c ParseFooterOsVersion
fn parse_footer_os_version(ptr: &[u8]) -> u32 {
    let mut parts = ptr.split(|&b| b == b'.');
    let parse_part = |part: Option<&[u8]>| -> u32 {
        part.unwrap_or_default().iter().fold(0, |acc, &b| acc * 10 + (b - b'0') as u32)
    };

    let major = parse_part(parts.next());
    let minor = parse_part(parts.next());
    let sub_minor = parse_part(parts.next());

    if parts.next().is_some() {
        return 0; // More than 3 parts indicates invalid input
    }

    (major << 14) | (minor << 7) | sub_minor
}

/// QUALCOMM:
/// Required to set keymaster boot state
///
/// (QcomModulePkg/Library/avb/VerifiedBoot.c ParseFooterSecPatch)
fn parse_footer_sec_patch(ptr: &[u8]) -> u32 {
    let mut parts = ptr.split(|&b| b == b'-');
    let parse_part = |part: Option<&[u8]>| -> u32 {
        part.unwrap_or_default().iter().fold(0, |acc, &b| acc * 10 + (b - b'0') as u32)
    };

    let year = parse_part(parts.next());
    let month = parse_part(parts.next());
    let day = parse_part(parts.next());

    // Validate the parsed values
    if year == 0 || year < 2000 || month == 0 || month > 12 || day == 0 || day > 31 {
        return 0;
    }

    (day << 11) | ((year - 2000) << 4) | month
}

/// QUALCOMM:
/// This is the minimal AVB/Keymaster configuration required to boot the board into Android. It
/// prepares keymaster and avb state by:
///
/// 1. Start keymaster app using QcomQseeProtocol (QcomModulePkg/Library/avb/KeymasterClient.c KeyMasterStartApp)
/// 2. Set keymaster ROT (QcomModulePkg/Library/avb/KeymasterClient.c KeyMasterSetRotAndBootState)
/// 3. Set keymaster boot state (QcomModulePkg/Library/avb/KeymasterClient.c KeyMasterSetRotAndBootState)
/// 4. Send VM milestone using QcomVerifiedBootProtocol (QcomModulePkg/Library/avb/VerifiedBoot.c LoadImageAndAuth)
pub fn qcom_setup_tz(efi_entry: &EfiEntry, slot_verify: &SlotVerifyData) -> Result<()> {
    efi_println!(efi_entry, "QcomQseeProtocol: Starting keymaster app");
    let keymaster = efi_entry
        .system_table()
        .boot_services()
        .find_first_and_open::<efi::protocol::qcom_qsee::QcomQseeProtocol>()?
        .start_app("keymaster")?;
    efi_println!(efi_entry, "QcomQseeProtocol: Keymaster app has been started");

    let is_unlocked_bytes: &[u8] = &[1];
    let digest_bytes = sha256(is_unlocked_bytes);

    let digest_hex: String = digest_bytes.iter().map(|byte| format!("{:02x}, ", byte)).collect();

    efi_println!(efi_entry, "QcomQseeProtocol: Keymaster set ROT = {}", digest_hex);
    efi_entry
        .system_table()
        .boot_services()
        .find_first_and_open::<efi::protocol::qcom_qsee::QcomQseeProtocol>()?
        .set_rot(keymaster, digest_bytes)?;
    efi_println!(efi_entry, "QcomQseeProtocol: Keymaster set ROT done");

    let (os_version, secure_patch) = match slot_verify
        .vbmeta_data()
        .iter()
        .find(|verify| verify.partition_name().to_str().unwrap() == "boot")
    {
        Some(&ref verify) => {
            let os_version_buffer = verify
                .get_property_value("com.android.build.boot.os_version")
                .ok_or(EfiAppError::NotFound)?;
            let secure_patch_buffer = verify
                .get_property_value("com.android.build.boot.security_patch")
                .ok_or(EfiAppError::NotFound)?;
            (
                parse_footer_os_version(os_version_buffer),
                parse_footer_sec_patch(secure_patch_buffer),
            )
        }
        None => return Err(GblEfiError::EfiAppError(EfiAppError::Unsupported)),
    };
    efi_println!(
        efi_entry,
        "SLOT_VERIFY: os_version = {}, secure_patch = {}",
        os_version,
        secure_patch
    );

    let boot_state = efi::protocol::qcom_qsee::KMBootState {
        is_unlocked: 1,
        public_key: [0u8; efi::protocol::qcom_qsee::AVB_SHA256_DIGEST_SIZE],
        color: 1,
        system_version: os_version,
        system_security_level: secure_patch,
    };
    efi_println!(efi_entry, "QcomQseeProtocol: Keymaster set BootState");
    efi_entry
        .system_table()
        .boot_services()
        .find_first_and_open::<efi::protocol::qcom_qsee::QcomQseeProtocol>()?
        .set_boot_state(keymaster, &boot_state)?;
    efi_println!(efi_entry, "QcomQseeProtocol: Keymaster set BootState done");

    efi_println!(efi_entry, "QcomVerifiedBootProtocol: VerifiedBoot Send milestone");
    efi_entry
        .system_table()
        .boot_services()
        .find_first_and_open::<efi::protocol::qcom_verified_boot::QcomVerifiedBootProtocol>()?
        .send_milestone()?;
    efi_println!(efi_entry, "QcomVerifiedBootProtocol: VerifiedBoot Send milestone done");

    Ok(())
}

/// QUALCOMM:
/// `bootdevice` and `boot_devices` are required bootconfig nodes to boot
///
/// (QcomModulePkg/Library/BootLib/UpdateCmdLine.c UpdateCmdLineParams)
pub fn qcom_finalize_bootconfig<'b, 'c>(
    efi_entry: &EfiEntry,
    bootconfig_builder: &'b mut BootConfigBuilder<'c>,
) -> Result<()> {
    efi_println!(efi_entry, "Trying to get BootDeviceBaseAddr variable");
    let mut buffer: [u8; 8] = [0; 8];
    efi_entry.system_table().runtime_services().get_variable(
        &QCOM_TOKEN_SPACE_GUID,
        "BootDeviceBaseAddr",
        &mut buffer,
    )?;
    let result = u64::from_ne_bytes(buffer);
    efi_println!(efi_entry, "Trying to get BootDeviceBaseAddr result: {:x}", result);

    let bootdevice_value = format!("androidboot.bootdevice={:x}.ufshc\n", result);
    let soc_bootdevice_value = format!("androidboot.boot_devices=soc/{:x}.ufshc\n", result);
    bootconfig_builder.add(&bootdevice_value)?;
    bootconfig_builder.add(&soc_bootdevice_value)?;

    Ok(())
}

/// QUALCOMM:
/// Not required to boot the board, but improves the device display experience
///
/// (QcomModulePkg/Library/BootLib/UpdateCmdLine.c GetDisplayCmdline)
pub fn qcom_get_command_line(efi_entry: &EfiEntry) -> Result<String> {
    let mut buffer: [u8; 256] = [0; 256];
    efi_entry.system_table().runtime_services().get_variable(
        &QCOM_TOKEN_SPACE_GUID,
        "DisplayPanelConfiguration",
        &mut buffer,
    )?;
    let result = core::str::from_utf8(&buffer).unwrap();
    efi_println!(efi_entry, "Trying to get DisplayPanelConfiguration result: {}", result);
    let dsi_display_value = format!("msm_drm.dsi_display0={}", result);
    Ok(dsi_display_value)
}

/// QUALCOMM:
/// Applies HYP overlays (required to boot).
///
/// (QcomModulePkg/Library/BootLib/UpdateCmdLine.c GetDisplayCmdline) to prepare the overlays
/// (QcomModulePkg/Library/BootLib/BootLinux.c DTBImgCheckAndAppendDT) to apply the overlays
pub fn qcom_apply_hyp_overlays(efi_entry: &EfiEntry, fdt: &mut Fdt<&mut [u8]>) -> Result<()> {
    const HEADER_SIZE: usize = size_of::<FdtHeader>();

    let binding = efi_entry
        .system_table()
        .boot_services()
        .find_first_and_open::<efi::protocol::qcom_scm::QcomScmProtocol>()?;
    let boot_info = binding.get_hyp_boot_info(&efi_entry)?;

    for i in 0..boot_info.primary_vm_info.num_dtbos {
        let dtbo_base =
            unsafe { boot_info.primary_vm_info.info.linux_aarch64[i as usize].dtbo_base };
        let header_buffer = offset_to_u8_buffer(dtbo_base.try_into().unwrap(), HEADER_SIZE);

        let header = FdtHeader::from_bytes_ref(&header_buffer)?;
        let overlay_buffer = offset_to_u8_buffer(dtbo_base.try_into().unwrap(), header.totalsize());

        let start = dtbo_base;
        let size = header.totalsize();
        efi_println!(&efi_entry, "HYP start = {} size = {}", start, size);

        // Second hyp overlay has wrong nodes which makes libfdt hang (TODO: give libufdt a try)
        if i == 0 {
            efi_println!(&efi_entry, "HYP: applying overlay");
            fdt.overlay_apply(overlay_buffer)?;
            efi_println!(&efi_entry, "HYP: overlay applied");
        } else if i == 1 {
            let mut result_overlay_buffer = vec![0u8; overlay_buffer.len()];
            let mut overlay_fdt =
                Fdt::new_from_init(&mut result_overlay_buffer[..], &overlay_buffer[..])?;
            // TODO: may be don't need after ufdt
            overlay_fdt.delete_node("fragment@1")?;
            overlay_fdt.delete_node("fragment@3")?;
            efi_println!(&efi_entry, "HYP: applying overlay after removing fragment@1 fragment@3");
            fdt.overlay_apply(&result_overlay_buffer)?;
            efi_println!(&efi_entry, "HYP: overlay applied");
        } else {
            efi_println!(
                &efi_entry,
                "HYP: WARNING MORE HYP FDT THEN WE EXPECTED (still trying to apply)"
            );
            efi_println!(&efi_entry, "HYP: applying overlay");
            fdt.overlay_apply(overlay_buffer)?;
            efi_println!(&efi_entry, "HYP: overlay applied");
        }
    }

    Ok(())
}

/// QUALCOMM:
/// Set reg/memory fdt property from QcomRamPartitionProtocol
///
/// (QcomModulePkg/Library/BootLib/Board.c ReadRamPartitions) to obtain ram partition data
/// (QcomModulePkg/Library/BootLib/UpdateDeviceTree.c UpdateRamPartitions) to apply ram partition
/// data
pub fn qcom_modify_fdt(efi_entry: &EfiEntry, fdt: &mut Fdt<&mut [u8]>) -> Result<()> {
    let bootargs_prop = CStr::from_bytes_with_nul(b"reg\0").unwrap();
    let memory_payload = fdt.set_property_placeholder("memory", bootargs_prop, 8 * 2 * 10)?;
    let mut memory_payload_off: usize = 0;

    efi_println!(&efi_entry, "QcomRamPartitionProtocol get_ram_partitions");
    let ram_partitions = efi_entry
        .system_table()
        .boot_services()
        .find_first_and_open::<efi::protocol::qcom_ram_partitions::QcomRamPartitionProtocol>()?
        .get_ram_partitions(&efi_entry)?;
    efi_println!(
        &efi_entry,
        "QcomRamPartitionProtocol get_ram_partitions after {}",
        ram_partitions.len()
    );

    for partition in ram_partitions {
        efi_println!(
            &efi_entry,
            "Partition: {:x} {:x}",
            partition.base,
            partition.available_length
        );
        for value in [partition.base, partition.available_length] {
            let value_buffer = value.to_be_bytes();
            memory_payload[memory_payload_off..][..value_buffer.len()]
                .clone_from_slice(&value_buffer);
            memory_payload_off += value_buffer.len();
        }
    }
    Ok(())
}

const FDT_ALIGNMENT: usize = 8;

pub enum FdtSource<'a> {
    EfiConfigurationTable(&'a [u8]),
    VendorBoot(&'a [u8]),
}

/// QUALCOMM:
/// Helper function to get nth overlay boundaries
fn find_dtb_by_index(
    efi_entry: &EfiEntry,
    gpt_devices: &mut EfiMultiBlockDevices,
    partition_name: &str,
    index: u8,
    dtb_offset: usize,
    dtb_size: usize,
) -> Result<(usize, usize)> {
    const HEADER_SIZE: usize = size_of::<FdtHeader>();
    let mut current: u8 = 0;
    let mut current_offset: usize = 0;
    let mut header_buffer: [u8; HEADER_SIZE] = [0; HEADER_SIZE];

    while current <= index && current_offset < dtb_size {
        let offset_to_read: usize = usize_add(dtb_offset, current_offset)?;
        efi_println!(efi_entry, "Iteration {} started offset = {}", current, offset_to_read);
        gpt_devices.read_gpt_partition_sync(
            partition_name,
            offset_to_read.try_into().unwrap(),
            &mut header_buffer,
        )?;
        let header = FdtHeader::from_bytes_ref(&header_buffer)?;

        if current == index {
            return Ok((current_offset, header.totalsize()));
        }

        current_offset = usize_add(current_offset, header.totalsize())?;
        current += 1;
    }

    Err(GblEfiError::EfiAppError(EfiAppError::InvalidInput))
}

/// QUALCOMM:
/// Take the nth FDT from main FDT partition (vendor_boot in most cases) if that's placed one
/// after another
///
/// (QcomModulePkg/Library/BootLib/LocateDeviceTree.c GetSocDtb)
pub fn qcom_vendor_boot_get_fdt<'a>(
    efi_entry: &EfiEntry,
    load: &'a mut [u8],
    gpt_devices: &mut EfiMultiBlockDevices,
    partition_name: &str,
    dtb_offset: usize,
    dtb_size: usize,
) -> Result<(FdtSource<'a>, &'a mut [u8])> {
    let (final_dtb_offset, final_dtb_size) =
        find_dtb_by_index(&efi_entry, gpt_devices, partition_name, 0, dtb_offset, dtb_size)?;

    efi_println!(
        efi_entry,
        "Found vendor dtb with index: {} Offset: {} Size: {}",
        0,
        final_dtb_offset,
        final_dtb_size
    );
    let (fdt_load_buffer, load) =
        aligned_subslice(load, FDT_ALIGNMENT)?.split_at_mut(final_dtb_size);
    let absolute_dtb_offset = usize_add(dtb_offset, final_dtb_offset)?;
    gpt_devices.read_gpt_partition_sync(
        partition_name,
        absolute_dtb_offset.try_into().unwrap(),
        fdt_load_buffer,
    )?;

    Ok((FdtSource::VendorBoot(fdt_load_buffer), load))
}

fn sha256(input: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    const INIT: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let mut h = INIT;

    let mut padded = Vec::with_capacity(input.len() + 64);
    padded.extend_from_slice(input);

    // Padding
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0x00);
    }

    let bit_len = (input.len() as u64) * 8;
    padded.extend_from_slice(&bit_len.to_be_bytes());

    // Process each 512-bit chunk
    for chunk in padded.chunks(64) {
        let mut w = [0u32; 64];
        for (i, word) in w.iter_mut().enumerate().take(16) {
            *word = u32::from_be_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }

        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }

        let mut a = h[0];
        let mut b = h[1];
        let mut c = h[2];
        let mut d = h[3];
        let mut e = h[4];
        let mut f = h[5];
        let mut g = h[6];
        let mut h_ = h[7];

        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h_.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h_ = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(h_);
    }

    let mut result = [0u8; 32];
    for (i, &val) in h.iter().enumerate() {
        result[4 * i..4 * i + 4].copy_from_slice(&val.to_be_bytes());
    }
    result
}

static mut IS_QCOM: Option<bool> = None;

pub fn is_qcom(efi_entry: &EfiEntry) -> bool {
    unsafe {
        if IS_QCOM.is_none() {
            IS_QCOM = Some(
                efi_entry
                    .system_table()
                    .boot_services()
                    .find_first_and_open::<efi::protocol::qcom_qsee::QcomQseeProtocol>()
                    .is_ok(),
            );
        }

        return IS_QCOM.unwrap();
    }
}
