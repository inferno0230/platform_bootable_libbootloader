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

//! Android boot support.

use crate::{
    constants::{Partition, FDT_ALIGNMENT, KERNEL_ALIGNMENT},
    device_tree::{
        DeviceTreeComponentSource, DeviceTreeComponentType, DeviceTreeComponentsRegistry,
    },
    fastboot::{
        run_gbl_fastboot, run_gbl_fastboot_stack, BufferPool, GblFastbootResult, GblTcpStream,
        GblUsbTransport, LoadedImageInfo, PinFutContainer, Shared,
    },
    gbl_println,
    ops::{PartitionBuffer, RebootMode},
    GblOps, Result,
};

use arrayvec::ArrayVec;
use bootparams::{
    bootconfig::{extract_bootconfig, BootConfigBuilder},
    commandline::CommandlineBuilder,
    entry::CommandlineParser,
};
use core::{array::from_fn, ffi::CStr, fmt::Write, ops::Range};
use dttable::DtTableImage;
use fastboot::local_session::LocalSession;
use fdt::{Fdt, FdtHeader, FDT_HEADER_SIZE};
use gbl_async::block_on;
use libbuild_number::BUILD_NUMBER;
use liberror::Error;
use libutils::{aligned_offset, aligned_subslice};
use misc::{AndroidBootMode, BootloaderMessage};
use safemath::SafeNum;

mod avf;
use avf::{avf_update_bootconfig, pkvm_describe_pvmfw_resvmem, pvmfw_place_in_memory};

pub mod vboot;
pub use vboot::{avb_verify_slot, PartitionsToVerify};

pub(crate) mod load;
pub(crate) use load::get_kernel;
use load::{android_load_verified, split, split_chunks, SlotSuffix};

/// Device tree bootargs property to store kernel command line.
pub const BOOTARGS_PROP: &CStr = c"bootargs";

/// A helper to convert a bytes slice containing a null-terminated string to `str`
fn cstr_bytes_to_str(data: &[u8]) -> core::result::Result<&str, Error> {
    Ok(CStr::from_bytes_until_nul(data)?.to_str()?)
}

/// If this list is modified, make sure to update the `ReadPartitionsToVerify` documentation in
/// `gbl/docs/gbl_efi_avb_protocol.md` accordingly.
const STANDARD_PARTITIONS: &[Partition] = &[
    Partition::Boot,
    Partition::VendorBoot,
    Partition::VendorKernelBoot,
    Partition::InitBoot,
    Partition::Dtb,
    Partition::Dtbo,
    Partition::Pvmfw,
];

fn get_fdt_offset<'b, 'c>(ops: &mut impl GblOps<'b, 'c>, fdt: &[u8]) -> Result<ArrayVec<u32, 10>> {
    let fit_header = FdtHeader::from_bytes_ref(fdt)?;
    let (fit_buffer, fdt_remains) = fdt.split_at(fit_header.totalsize());

    /* TBD: Handle the case where metadata is not found in FIT */
    let metadata_header = FdtHeader::from_bytes_ref(fdt_remains)?;
    let (metadata_buffer, _fdt_remains) = fdt_remains.split_at(metadata_header.totalsize());

    /* TBD: Add error handling */
    let selected_config = ops.select_fit_config(fit_buffer, metadata_buffer).unwrap();

    let fit_fdt = Fdt::new(fit_buffer).unwrap();
    let fdts = fit_fdt.get_property_by_offset(selected_config as i32, c"fdt").unwrap();
    let segments: ArrayVec<&[u8], 10> = fdts.split(|&byte| byte == b'\0').collect();

    let image_path: &CStr = c"/images/";
    let mut selected_fdt: ArrayVec<u32, 10> = Default::default();
    for segment in segments {
        if !segment.is_empty() {
            let mut seg_slice = segment.to_vec();
            seg_slice.push(0);
            match CStr::from_bytes_with_nul(&seg_slice) {
                Ok(cstr) => {
                    let data_off = fit_fdt
                        .get_property(
                            core::str::from_utf8(
                                [image_path.to_bytes(), cstr.to_bytes()].concat().as_slice(),
                            )
                            .unwrap(),
                            c"data-offset",
                        )
                        .unwrap();

                    let fdt_offset = u32::from_be_bytes(
                        data_off.try_into().map_err(|_| Error::Other(Some("not a u32 value")))?,
                    );

                    selected_fdt.push(fdt_offset);
                }
                Err(e) => {
                    gbl_println!(ops, "Error: {:?}", e);
                }
            }
        }
    }

    Ok(selected_fdt)
}

fn get_fdt<'a>(
    fit: &'a [u8],
    remains: &'a mut [u8],
    fdt_off: u32,
) -> Result<(&'a [u8], &'a mut [u8])> {
    let aligned_buffer = aligned_subslice(remains, FDT_ALIGNMENT)?;
    let header_slice = aligned_buffer
        .get_mut(..FDT_HEADER_SIZE)
        .ok_or(Error::BufferTooSmall(Some(FDT_HEADER_SIZE)))?;

    header_slice.copy_from_slice(
        &fit.get((fdt_off as usize)..(fdt_off as usize + FDT_HEADER_SIZE))
            .ok_or(Error::BufferTooSmall(Some(FDT_HEADER_SIZE)))?,
    );

    let fdt_size = match FdtHeader::from_bytes_ref(&header_slice) {
        Ok(header) => Ok(header.totalsize()),
        Err(e) => Err(e),
    }
    .unwrap();

    let (aligned_buffer, aligned_buffer_remains) = aligned_buffer
        .split_at_mut_checked(fdt_size)
        .ok_or(Error::Other(Some("Provided buffer is too small")))?;

    aligned_buffer.copy_from_slice(
        &fit.get((fdt_off as usize)..(fdt_off as usize + fdt_size))
            .ok_or(Error::BufferTooSmall(Some(fdt_size)))?,
    );

    Ok((aligned_buffer, aligned_buffer_remains))
}

/// Loads Android images from the given slot on disk and fixes up bootconfig, commandline, and FDT.
///
/// On success, returns a tuple of (ramdisk, fdt, kernel, unused buffer).
pub fn android_load_verify_fixup<'a, 'b, 'c>(
    ops: &mut impl GblOps<'b, 'c>,
    slot: u8,
    is_recovery: bool,
    mut load: LoadBuffer<'a>,
) -> Result<(&'a mut [u8], &'a mut [u8], &'a mut [u8], &'a mut [u8])> {
    // Performs libavb verification first.

    // Collects preloaded partition buffers from the platform.
    // We need to first store all buffers and then create slices from them. Because they are
    // opaque objects that need to be dereferenced to yield slices.
    let mut preloaded = vboot::ArrayMaxParts::new();
    let mut partitions = PartitionsToVerify::default();
    // Adds all standard partitions on this device to verification. AVB will only verify
    // partitions that have a hash descriptor in the vbmeta. Others will be ignored.
    //
    // TODO(b/430068343): Also include vendor provided partitions for verification.
    for part in STANDARD_PARTITIONS {
        match ops.get_partition_buffer(*part) {
            Ok(v) => preloaded.push((part, v)),
            Err(Error::NotFound) => {
                if ops.partition_size(&part.slotted(slot)?)?.is_some() {
                    partitions.try_push(part.name_cstr())?
                }
            }
            Err(e) => return Err(e.into()),
        }
    }

    for v in &mut preloaded {
        match v {
            (n, PartitionBuffer::Preloaded(ref v)) => {
                partitions.try_push_preloaded(n.name_cstr(), v)?
            }
            (n, PartitionBuffer::Designated(ref mut v)) => {
                partitions.try_push_to_load(n.name_cstr(), v)?
            }
        }
    }

    let (verify_data, color, unlocked) = avb_verify_slot(ops, slot, &mut partitions)?;
    let images = android_load_verified(ops, slot, unlocked, &verify_data, &mut load)?;
    let enable_avf = !images.pvmfw.is_empty();

    // Fixes up bootconfig.

    let mut bootconfig_builder = BootConfigBuilder::new(images.unused)?;
    for entry in CommandlineParser::new(verify_data.cmdline().to_str().unwrap()) {
        write!(bootconfig_builder, "{}\n", entry?).map_err(Error::from)?;
    }
    write!(bootconfig_builder, "androidboot.verifiedbootstate={}\n", color).map_err(Error::from)?;
    if !is_recovery {
        bootconfig_builder.add("androidboot.force_normal_boot=1\n")?;
    }
    write!(bootconfig_builder, "androidboot.slot_suffix={}\n", &SlotSuffix::new(slot)? as &str)
        .map_err(Error::from)?;
    // Placeholder value for now. Userspace can use this value to tell if device is booted with GBL.
    // TODO(yochiang): Generate useful value like version, build_incremental in the bootconfig.
    bootconfig_builder.add("androidboot.gbl.version=0\n")?;
    write!(bootconfig_builder, "androidboot.gbl.build_number={BUILD_NUMBER}\n")
        .map_err(Error::from)?;
    // Add bootconfig from vendor_boot
    bootconfig_builder.add_with(|_, out| {
        out.get_mut(..images.vendor_bootconfig.len())
            .ok_or(Error::BufferTooSmall(Some(images.vendor_bootconfig.len())))?
            .clone_from_slice(images.vendor_bootconfig);
        Ok(images.vendor_bootconfig.len())
    })?;
    // Adds AVF-specific bootconfig.
    if enable_avf {
        avf_update_bootconfig(ops, &mut bootconfig_builder)?;
    }
    let bootconfig_sz = bootconfig_builder.config_bytes().len();
    let bootconfig_supported = images.bootconfig_supported();

    // Fixes up FDT.

    #[derive(Debug, PartialEq)]
    enum FitStatus {
        PresentDtbo,
        PresentDtb,
        NotPresent,
    }

    let mut fit_present: FitStatus = FitStatus::NotPresent;

    let mut components = DeviceTreeComponentsRegistry::new();
    let (_, remains) = split(images.unused, bootconfig_sz)?;
    let mut overlays_res: ArrayVec<&[u8], 10> = ArrayVec::new();

    // TODO(b/353272981): Remove get_custom_device_tree
    let (remains, base, overlays) = match ops.get_custom_device_tree() {
        Some(v) => (remains, v, &[][..]),
        _ => {
            let mut remains = remains;
            let base: &[u8];

            if images.dtbo.len() > 0 {
                // TODO(b/384964561, b/374336105): Investigate if we can avoid additional copy.
                match DtTableImage::from_bytes(images.dtbo) {
                    Ok(_table) => {
                        fit_present = FitStatus::NotPresent;
                    }
                    _ => {
                        fit_present = FitStatus::PresentDtbo;
                    }
                }
            };

            if images.dtb_part.len() > 0 {
                match DtTableImage::from_bytes(images.dtb_part) {
                    Ok(_dttable) => {
                        gbl_println!(ops, "Dttable found in DTB");
                    }
                    _ => {
                        if fit_present == FitStatus::PresentDtbo {
                            return Err(Error::Other(Some("Multiple FIT images found!")).into());
                        } else {
                            fit_present = FitStatus::PresentDtb;
                        }
                    }
                }
            }

            if fit_present == FitStatus::PresentDtbo {
                gbl_println!(ops, "Found FIT in DTBO");

                let fdt = images.dtbo;
                let fit_header = FdtHeader::from_bytes_ref(fdt)?;

                let selected_fdt = get_fdt_offset(ops, fdt).unwrap();

                let base_off = selected_fdt[0] + fit_header.totalsize() as u32;
                (base, remains) = get_fdt(fdt, remains, base_off).unwrap();

                /* Only for debugging */
                let base_fdt = Fdt::new(base).unwrap();
                let comp = CStr::from_bytes_with_nul(base_fdt.get_property("/", c"model").unwrap())
                    .unwrap()
                    .to_str()
                    .unwrap();

                gbl_println!(ops, "base FDT: {:?}", comp);

                for fdt_off in &selected_fdt[1..] {
                    let fdt_act_off = fdt_off + fit_header.totalsize() as u32;
                    let overlay_fdt: &[u8];
                    (overlay_fdt, remains) = get_fdt(fdt, remains, fdt_act_off).unwrap();
                    overlays_res.push(overlay_fdt);

                    /* Only for debugging */
                    let ov_fdt = Fdt::new(overlay_fdt).unwrap();
                    let comp =
                        CStr::from_bytes_with_nul(ov_fdt.get_property("/", c"model").unwrap())
                            .unwrap()
                            .to_str()
                            .unwrap();

                    gbl_println!(ops, "overlay FDT: {:?}", comp);
                }

                (remains, base, &overlays_res[..])
            } else if fit_present == FitStatus::PresentDtb {
                gbl_println!(ops, "Found FIT in DTB");

                let fdt = images.dtb_part;
                let fit_header = FdtHeader::from_bytes_ref(fdt)?;

                let selected_fdt = get_fdt_offset(ops, fdt).unwrap();

                let base_off = selected_fdt[0] + fit_header.totalsize() as u32;
                (base, remains) = get_fdt(fdt, remains, base_off).unwrap();

                for fdt_off in &selected_fdt[1..] {
                    let fdt_act_off = fdt_off + fit_header.totalsize() as u32;
                    let overlay_fdt: &[u8];
                    (overlay_fdt, remains) = get_fdt(fdt, remains, fdt_act_off).unwrap();
                    overlays_res.push(overlay_fdt);
                }

                (remains, base, &overlays_res[..])
            } else {
                gbl_println!(ops, "No FIT found in DTB/DTBO ptn");

                if images.dtbo.len() > 0 {
                    gbl_println!(ops, "Handling device trees from dtbo");
                    remains = components.append_from_dttable(
                        DeviceTreeComponentSource::Dtbo,
                        DeviceTreeComponentType::Overlay,
                        &DtTableImage::from_bytes(images.dtbo)?,
                        remains,
                    )?;
                }

                if images.dtb_part.len() > 0 {
                    gbl_println!(ops, "Handling device trees from dtb");
                    let dttable = DtTableImage::from_bytes(images.dtb_part)?;
                    remains = components.append_from_dttable(
                        DeviceTreeComponentSource::Dtb,
                        DeviceTreeComponentType::DeviceTree,
                        &dttable,
                        remains,
                    )?;
                }

                if images.dtb.len() > 0 {
                    gbl_println!(ops, "Handling device tree from boot/vendor_boot");
                    remains = if FdtHeader::from_bytes_ref(images.dtb).is_ok() {
                        gbl_println!(ops, "Device tree found in boot/vendor_boot");
                        components.append(
                            ops,
                            DeviceTreeComponentSource::Boot,
                            DeviceTreeComponentType::DeviceTree,
                            images.dtb,
                            remains,
                        )?
                    } else if let Ok(table) = DtTableImage::from_bytes(images.dtb) {
                        gbl_println!(
                            ops,
                            "Dttable with {} entries found in boot/vendor_boot",
                            table.entries_count()
                        );
                        components.append_from_dttable(
                            DeviceTreeComponentSource::Boot,
                            DeviceTreeComponentType::DeviceTree,
                            &table,
                            remains,
                        )?
                    } else {
                        return Err(Error::Other(Some(
                            "Invalid or unrecognized device tree format in boot/vendor_boot",
                        ))
                        .into());
                    }
                }

                gbl_println!(ops, "Selecting device tree components");
                ops.select_device_trees(&mut components)?;
                let (base, overlays) = components.selected()?;
                (remains, base, overlays)
            }
        }
    };
    let fdt_load = match images.fdt_fixup.is_empty() {
        true => aligned_subslice(remains, FDT_ALIGNMENT)?,
        _ => images.fdt_fixup,
    };
    let mut fdt = Fdt::new_from_init(&mut fdt_load[..], base)?;

    gbl_println!(ops, "Applying {} overlays", overlays.len());
    fdt.multioverlay_apply(overlays)?;
    gbl_println!(ops, "Overlays applied");
    // `DeviceTreeComponentsRegistry` internally uses ArrayVec which causes it to have a default
    // life time equal to the scope it lives in. This is unnecessarily strict and prevents us from
    // accessing `load` buffer.
    drop(components);
    drop(overlays_res);

    // Updates the FDT commandline.
    // Reserves 1024 bytes for separators and fixup
    fdt_append_bootarg(ops, &mut fdt, [images.boot_cmdline, images.vendor_cmdline], 1024)?;

    // TODO(b/429168146): re-enable once allocation issue is fixed
    if false {
        // Place pvmfw binary into reserved memory
        if enable_avf {
            let pvmfw_image_buf = pvmfw_place_in_memory(ops, images.pvmfw, [&[]; 4])?;
            pkvm_describe_pvmfw_resvmem(&mut fdt, &pvmfw_image_buf)?;
            gbl_println!(ops, "AVF: init success");
        }
    }

    fdt.shrink_to_fit()?;

    let final_command_line = CStr::from_bytes_until_nul(fdt.get_property("chosen", BOOTARGS_PROP)?)
        .map_err(Error::from)?;
    gbl_println!(ops, "final cmdline: \"{}\"", final_command_line.to_str().unwrap());

    let ramdisk_addr = images.ramdisk.as_ptr() as usize;
    // Notes: We keep bootconfig in the ramdisk regardless of whether it is supported for simplicity
    // and in case device is using boot v3+vendor_boot v4 combination where Android 11 and
    // Android 12+ are indistinguishable.
    let bootconfig_off = images.ramdisk.len();
    let fdt_len = fdt.header_ref()?.actual_size();
    let fdt_addr = fdt_load.as_ptr() as usize;
    let kernel_len = images.kernel.len();
    let kernel_addr = images.kernel.as_ptr() as usize;

    // Notifies platform to process loaded partitions before final bootconfig and FDT fixup, so
    // that backend can add fixup items that depend on certain partition data.
    //
    // Need to explicitly releases the partition buffers for the backend to safely inspect, update
    // or release them.
    drop(verify_data);
    drop(partitions);
    drop(preloaded);
    ops.sync_partition_buffer(false)?;

    match load {
        LoadBuffer::Designated { ramdisk, kernel, fdt } => {
            // Fixes up bootconfig.
            let bootconfig = fixup_bootconfig(ops, &mut ramdisk[bootconfig_off..], bootconfig_sz)?;
            let ramdisk_len = bootconfig_off + bootconfig.config_bytes().len();
            let (ramdisk, remains) = ramdisk.split_at_mut(ramdisk_len);
            // Fixes up FDT.
            fixup_dt(ops, fdt, ramdisk, !bootconfig_supported)?;
            Ok((ramdisk, fdt, &mut kernel[..kernel_len], remains))
        }
        LoadBuffer::Monolithic(load) => {
            let [ramdisk_off, fdt_off, kernel_off] =
                [ramdisk_addr, fdt_addr, kernel_addr].map(|v| v - (load.as_ptr() as usize));
            // Buffer currently has layout
            //
            // +------------------------+
            // | ramdisk                |
            // +------------------------+
            // | bootconfig             |
            // +------------------------+
            // | FDT                    |
            // +------------------------+
            // | unused                 |
            // +------------------------+
            // | kernel                 |
            // +------------------------+
            //
            // Move FDT backward to make space for bootconfig fixup.
            let fdt_temp_off = kernel_off - fdt_len;
            load[fdt_off..kernel_off].copy_within(..fdt_len, fdt_temp_off - fdt_off);
            // Fixes up bootconfig.
            let bootconfig =
                fixup_bootconfig(ops, &mut load[bootconfig_off..][..fdt_temp_off], bootconfig_sz)?;
            let ramdisk_len = bootconfig_off + bootconfig.config_bytes().len();
            // Move FDT forward to make space for its fixup.
            let fdt_off = aligned_offset(&load[ramdisk_len..], FDT_ALIGNMENT)? + ramdisk_len;
            load[..kernel_off].copy_within(fdt_temp_off.., fdt_off);
            // Fixes up FDT.
            let (ramdisk, fdt) = load[..kernel_off].split_at_mut(fdt_off);
            let fdt_len = fixup_dt(ops, fdt, &ramdisk[..ramdisk_len], !bootconfig_supported)?;
            // Moves the kernel forward to reserve as much space as possible. This is in case there
            // is not enough memory after `load`, i.e. the memory after it is not mapped or is
            // reserved.
            let mut kernel_new =
                (SafeNum::from(fdt_off) + fdt_len).try_into().map_err(Error::from)?;
            kernel_new += aligned_offset(&mut load[kernel_new..], KERNEL_ALIGNMENT)?;
            load.copy_within(kernel_off..kernel_off + kernel_len, kernel_new);
            let chunks = [ramdisk_off, fdt_off - ramdisk_off, kernel_new - fdt_off, kernel_len];
            let ([_, ramdisk, fdt, kernel], unused) = split_chunks(load, &chunks);
            Ok((&mut ramdisk[..ramdisk_len], fdt, kernel, unused))
        }
    }
}

/// Helper for appending one or more commandline strings to FDT chosen/bootarg
///
/// # Args
///
/// * `ops`: An implementation of GblOps.
/// * `fdt`: Target FDT to append to.
/// * `cmds`: Commandline strings to add.
/// * `extra_reserved`: Additional empty space to add.
fn fdt_append_bootarg<'a, 'b, 'c>(
    ops: &mut impl GblOps<'b, 'c>,
    fdt: &mut Fdt<&mut [u8]>,
    cmds: impl IntoIterator<Item = &'a str> + Clone,
    extra_reserved: usize,
) -> Result<()> {
    let curr = fdt.get_property("chosen", BOOTARGS_PROP).map(|v| v.len()).unwrap_or(0);
    let cmds_len = cmds.clone().into_iter().map(|v| v.len() + 1).sum::<usize>();
    let total = curr + cmds_len + 1 + extra_reserved;
    let buffer = fdt.set_property_placeholder("chosen", BOOTARGS_PROP, total)?;
    let mut builder = CommandlineBuilder::new_from_prefix(&mut buffer[..])?;
    for v in cmds {
        // The commandline to be added may be from bootconfig which allows ":=". Emit a warning
        // just in case.
        if v.find(":=").is_some() {
            gbl_println!(ops, "{v},  \":=\" assignment may not be supported");
        }
        builder.add(v)?;
    }

    // It has been observed that some OS call `from_utf8` on the entire bootarg buffer to decode,
    // which will pick up everything after the null terminator. Thus zeroize the remaining to
    // prevent OS from trying to think they are valid data.
    builder.zeroize_remains();
    Ok(())
}

/// Helper for performing platform custom FDT fixup, setting of `linux,initrd-start/end` and
/// optionally appending bootconfig as bootarg in FDT.
///
/// # Args
///
/// * `ops`: An implementation of GblOps.
/// * `fdt`: Target FDT to fixup.
/// * `ramdisk`: Target ramdisk for setting `linux,initrd-start/end`
/// * `append_bootconfig`: Set to true to append bootconfig from ramdisk as bootarg.
fn fixup_dt<'a, 'b, 'c>(
    ops: &mut impl GblOps<'b, 'c>,
    fdt: &mut [u8],
    ramdisk: &[u8],
    append_bootconfig: bool,
) -> Result<usize> {
    let mut fdt = Fdt::new_mut(fdt)?;
    let Range { start, end } = ramdisk.as_ptr_range();
    let ramdisk_addr = u64::try_from(start as usize)?;
    let ramdisk_end = u64::try_from(end as usize)?;
    fdt.set_property("chosen", c"linux,initrd-start", &ramdisk_addr.to_be_bytes())?;
    fdt.set_property("chosen", c"linux,initrd-end", &ramdisk_end.to_be_bytes())?;
    gbl_println!(ops, "linux,initrd-start: {:#x}", ramdisk_addr);
    gbl_println!(ops, "linux,initrd-end: {:#x}", ramdisk_end);
    if append_bootconfig {
        fdt_append_bootarg(ops, &mut fdt, extract_bootconfig(ramdisk)?.split('\n'), 0)?;
    }
    // Make sure we provide an actual device tree size, so FW can calculate amount of space
    // available for fixup.
    fdt.shrink_to_fit()?;
    // TODO(b/353272981): Make a copy of current device tree and verify provided fixup.
    // TODO(b/353272981): Handle buffer too small
    ops.fixup_device_tree(fdt.as_mut())?;
    fdt.shrink_to_fit()?;
    Ok(fdt.header_ref()?.actual_size())
}

/// Helper for performing platform custom bootconfig fixup.
///
/// # Args
///
/// * `ops`: An implementation of GblOps.
/// * `buf`: Buffer containing an existing bootconfig.
/// * `curr_bootconfig_sz`: The size including trailer of the existing bootconfig.
fn fixup_bootconfig<'a, 'b, 'c>(
    ops: &mut impl GblOps<'b, 'c>,
    buf: &'a mut [u8],
    curr_bootconfig_sz: usize,
) -> Result<BootConfigBuilder<'a>> {
    let mut builder = BootConfigBuilder::from_prefix_unchecked(buf, curr_bootconfig_sz)?;
    // Adds platform-specific bootconfig.
    builder.add_with(|bytes, out| {
        Ok(ops.fixup_bootconfig(&bytes, out)?.map(|slice| slice.len()).unwrap_or(0))
    })?;
    Ok(builder)
}

/// Gets the target slot to boot.
///
/// * If GBL is slotless (`GblOps::get_current_slot()` returns `Error::Unsupported`), the API
///   behaves the same as `GblOps::get_next_slot()`.
/// * If GBL is slotted, the API behaves the same as `GblOps::get_current_slot()` and
///   `mark_boot_attempt` is ignored.
/// * Default to A slot if slotting backend is not implemented on the platform.
pub(crate) fn get_boot_slot<'a, 'b, 'c>(
    ops: &mut impl GblOps<'a, 'b>,
    mark_boot_attempt: bool,
) -> Result<char> {
    let slot = match ops.get_current_slot() {
        // Slotless bootloader
        Err(Error::Unsupported) => {
            gbl_println!(ops, "GBL is Slotless.");
            ops.get_next_slot(mark_boot_attempt)
        }
        v => v,
    };
    match slot {
        Ok(slot) => Ok(slot.suffix.0),
        Err(Error::Unsupported) | Err(Error::NotFound) => {
            // Default to slot A if slotting is not supported.
            // Slotless partition name is currently not supported. Revisit if this causes problems.
            gbl_println!(ops, "Slotting is not supported. Choose A slot by default");
            Ok('a')
        }
        Err(e) => {
            gbl_println!(ops, "Failed to get boot slot: {e}");
            Err(e.into())
        }
    }
}

/// Provides methods to run GBL fastboot.
pub struct GblFastbootEntry<'d, G> {
    pub(crate) ops: &'d mut G,
    pub(crate) load: &'d mut [u8],
    pub(crate) result: &'d mut GblFastbootResult,
}

impl<'a, 'd, 'e, G> GblFastbootEntry<'d, G>
where
    G: GblOps<'a, 'e>,
{
    /// Runs GBL fastboot with the given buffer pool, tasks container, and usb/tcp/local transport
    /// channels.
    ///
    /// # Args
    ///
    /// * `buffer_pool`: An implementation of `BufferPool` wrapped in `Shared` for allocating
    ///    download buffers.
    /// * `tasks`: An implementation of `PinFutContainer` used as task container for GBL fastboot to
    // /   schedule dynamically spawned async tasks.
    /// * `local`: An implementation of `LocalSession` which exchanges fastboot packet from platform
    ///   specific channels i.e. UX.
    /// * `usb`: An implementation of `GblUsbTransport` that represents USB channel.
    /// * `tcp`: An implementation of `GblTcpStream` that represents TCP channel.
    pub async fn run<'b: 'c, 'c>(
        self,
        buffer_pool: &'b Shared<impl BufferPool>,
        tasks: impl PinFutContainer<'c> + 'c,
        local: Option<impl LocalSession>,
        usb: Option<impl GblUsbTransport>,
        tcp: Option<impl GblTcpStream>,
    ) where
        'a: 'c,
        'd: 'c,
    {
        *self.result =
            run_gbl_fastboot(self.ops, buffer_pool, tasks, local, usb, tcp, self.load).await;
    }

    /// Runs fastboot with N pre-allocated async worker tasks.
    ///
    /// Comparing  to `Self::run()`, this API   simplifies the input by handling the implementation of
    /// `BufferPool` and `PinFutContainer` internally . However it only supports up to N parallel
    /// tasks where N is determined at build time. The download buffer will be split into N chunks
    /// evenly.
    ///
    /// The choice of N depends on the level of parallelism the platform can support. For platform
    /// with `n` storage devices that can independently perform non-blocking IO, it will required
    /// `N = n + 1` in order to achieve parallel flashing to all storages plus a parallel download.
    /// However, it is common for partitions that need to be flashed to be on the same block device
    /// so flashing of them becomes sequential, in which case N can be smaller. Caller should take
    /// into consideration usage pattern for determining N. If platform only has one physical disk
    /// or does not expect disks to be parallelizable, a common choice is N=2 which allows
    /// downloading and flashing to be performed in parallel.
    pub fn run_n<const N: usize>(
        self,
        download: &mut [u8],
        local: Option<impl LocalSession>,
        usb: Option<impl GblUsbTransport>,
        tcp: Option<impl GblTcpStream>,
    ) {
        if N < 1 {
            return self.run_n::<1>(download, local, usb, tcp);
        }
        // Splits into N download buffers.
        let mut arr: [_; N] = from_fn(|_| Default::default());
        for (i, v) in download.chunks_exact_mut(download.len() / N).enumerate() {
            arr[i] = v;
        }
        let bufs = &mut arr[..];
        *self.result =
            block_on(run_gbl_fastboot_stack::<N>(self.ops, bufs, local, usb, tcp, self.load));
    }
}

/// Contains load buffer
pub enum LoadBuffer<'a> {
    /// Single contiguous load buffer for everything.
    Monolithic(&'a mut [u8]),
    /// Designated buffers for kernel/ramdisk/fdt separately.
    Designated {
        /// Kernel load buffer,
        kernel: &'a mut [u8],
        /// Ramdisk load buffer,
        ramdisk: &'a mut [u8],
        /// FDT load buffer,
        fdt: &'a mut [u8],
    },
}

impl<'a> LoadBuffer<'a> {
    /// Creates an instance that borrows internal buffers.
    pub fn as_borrowed(&mut self) -> LoadBuffer<'_> {
        match self {
            LoadBuffer::Monolithic(v) => LoadBuffer::Monolithic(&mut v[..]),
            LoadBuffer::Designated { kernel, ramdisk, fdt } => LoadBuffer::Designated {
                kernel: &mut kernel[..],
                ramdisk: &mut ramdisk[..],
                fdt: &mut fdt[..],
            },
        }
    }

    /// Consumes and returns the largest buffer from the load buffer.
    pub fn into_largest(self) -> &'a mut [u8] {
        match self {
            LoadBuffer::Monolithic(v) => &mut v[..],
            LoadBuffer::Designated { kernel, ramdisk, fdt } => {
                let mut all = [&mut kernel[..], &mut ramdisk[..], &mut fdt[..]];
                core::mem::take(all.iter_mut().max_by_key(|v| v.len()).unwrap())
            }
        }
    }

    /// Gets the largest buffer from the load buffer.
    pub fn get_largest(&mut self) -> &mut [u8] {
        self.as_borrowed().into_largest()
    }
}

impl<'a> From<&'a mut [u8]> for LoadBuffer<'a> {
    fn from(val: &'a mut [u8]) -> Self {
        Self::Monolithic(val)
    }
}

/// Runs full Android bootloader bootflow before kernel handoff.
///
/// The API performs slot selection, handles boot mode, fastboot and loads and verifies Android from
/// disk.
///
/// # Args:
///
/// * `ops`: An implementation of `GblOps`.
/// * `load`: Buffer for loading various Android images.
/// * `run_fastboot`: A closure for running GBL fastboot. The closure is passed a
///   `GblFastbootEntry` type which provides methods for running GBL fastboot. The caller is
///   responsible for preparing the required inputs and calling the method in the closure. See
///   `GblFastbootEntry` for more details.
///
/// On success, returns a tuple of slices corresponding to `(ramdisk, FDT, kernel, unused)`
pub fn android_main<'a, 'b, 'c, G: GblOps<'a, 'b>>(
    ops: &mut G,
    mut load: LoadBuffer<'c>,
    run_fastboot: impl FnOnce(GblFastbootEntry<'_, G>),
) -> Result<(&'c mut [u8], &'c mut [u8], &'c mut [u8], &'c mut [u8])> {
    let (bcb_buffer, _) = load
        .get_largest()
        .split_at_mut_checked(BootloaderMessage::SIZE_BYTES)
        .ok_or(Error::BufferTooSmall(Some(BootloaderMessage::SIZE_BYTES)))
        .inspect_err(|e| gbl_println!(ops, "Buffer too small for reading misc. {e}"))?;
    ops.read_from_partition_sync("misc", 0, &mut *bcb_buffer)
        .inspect_err(|e| gbl_println!(ops, "Failed to read misc partition: {e}"))?;
    let bcb = BootloaderMessage::from_bytes_ref(bcb_buffer)
        .inspect_err(|e| gbl_println!(ops, "Failed to parse bootloader messgae: {e}"))?;
    let boot_mode = bcb
        .boot_mode()
        .inspect_err(|e| gbl_println!(ops, "Failed to parse BCB boot mode ({e}). Ignored"))
        .unwrap_or(AndroidBootMode::Normal);
    gbl_println!(ops, "Boot mode from BCB: {}", boot_mode);

    if matches!(boot_mode, AndroidBootMode::BootloaderBootOnce) {
        let mut zeroed_command = [0u8; misc::COMMAND_FIELD_SIZE];
        ops.write_to_partition_sync(
            "misc",
            misc::COMMAND_FIELD_OFFSET.try_into().unwrap(),
            &mut zeroed_command,
        )?;
    }

    // Checks platform reboot reason.
    let reboot_mode = ops
        .get_reboot_mode()
        .inspect_err(|e| {
            gbl_println!(ops, "Failed to get reboot reason from platform: {e}. Ignored.")
        })
        .unwrap_or(RebootMode::Normal);
    gbl_println!(ops, "Reboot reason from platform: {reboot_mode:?}");

    // Checks and enters fastboot.
    let result = &mut Default::default();
    if matches!(reboot_mode, RebootMode::Bootloader)
        || matches!(boot_mode, AndroidBootMode::BootloaderBootOnce)
        || ops
            .should_stop_in_fastboot()
            .inspect_err(|e| {
                gbl_println!(ops, "Warning: error while checking fastboot trigger ({:?})", e);
                gbl_println!(ops, "Ignoring error and continuing with normal boot");
            })
            .unwrap_or(false)
    {
        gbl_println!(ops, "Entering fastboot mode...");
        // TODO(): Use actual load buffer for the desinated case.
        run_fastboot(GblFastbootEntry { ops, load: load.get_largest(), result });
        gbl_println!(ops, "Leaving fastboot mode...");
        // Checks if "fastboot boot" has loaded an android image.
        if matches!(&result.loaded_image_info, Some(LoadedImageInfo::Android { .. })) {
            gbl_println!(ops, "Booting from \"fastboot boot\"");
            return Ok(result.split_loaded_android(load.into_largest()).unwrap());
        }

        // Device state or disk content might have changed. Re-sync preloaded partition buffer.
        ops.sync_partition_buffer(true)?;
    }

    // Checks whether fastboot has set a different active slot. Reboot if it does.
    let slot_suffix = get_boot_slot(ops, true)?;
    if result.last_set_active_slot.unwrap_or(slot_suffix) != slot_suffix {
        gbl_println!(ops, "Active slot changed by \"fastboot set_active\". Reset..");
        ops.reboot();
        return Err(Error::UnexpectedReturn.into());
    }

    // Currently we assume slot suffix only takes value within 'a' to 'z'. Revisit if this
    // is not the case.
    //
    // It's a little awkward to convert suffix char to integer which will then be converted
    // back to char by the API. Consider passing in the char bytes directly.
    let slot_idx = (u64::from(slot_suffix) - u64::from('a')).try_into().unwrap();

    let is_recovery = matches!(reboot_mode, RebootMode::Recovery)
        || matches!(boot_mode, AndroidBootMode::Recovery);
    android_load_verify_fixup(ops, slot_idx, is_recovery, load)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{
        fastboot::test::{make_expected_usb_out, SharedTestListener, TestLocalSession},
        gbl_avb::state::{BootStateColor, KeyValidationStatus},
        ops::test::{into_refmut_bytes, slot, FakeGblOps, FakeGblOpsStorage},
    };
    use bootparams::bootconfig::{BootConfigBuilder, BOOTCONFIG_TRAILER_SIZE};
    use libbuild_number::BUILD_NUMBER;
    use libtestutils::AlignedBuffer;
    use std::{
        ascii::escape_default,
        cell::RefCell,
        collections::{BTreeMap, HashMap},
        ffi::CString,
        fs,
        path::Path,
        str::from_utf8,
        string::String,
    };

    const TEST_ROLLBACK_INDEX_LOCATION: usize = 1;

    // The vendor bootconfig in the generated vendor boot image.
    // See libgbl/testdata/gen_test_data.py for test data generation.
    pub(crate) const TEST_VENDOR_BOOTCONFIG: &str =
        "androidboot.config_1=val_1\x0aandroidboot.config_2=val_2\x0a";

    /// Digest of public key used to execute AVB.
    pub(crate) const TEST_PUBLIC_KEY_DIGEST: &str =
        "7ec02ee1be696366f3fa91240a8ec68125c4145d698f597aa2b3464b59ca7fc3";

    // Test data path
    const TEST_DATA_PATH: &str = "external/gbl/libgbl/testdata/android";

    // Expected FDT properties provided by `dtb_a`.
    const EXPECTED_DTB_PROPS_A: &[(&str, &CStr, Option<&[u8]>)] =
        &[("/chosen", c"dtb_slot", Some(b"a\0"))];

    // Expected FDT properties aplied by `dtbo_a`.
    const EXPECTED_DTBO_PROPS_A: &[(&str, &CStr, Option<&[u8]>)] = &[
        ("/chosen/first_overlay", c"overlay_a_property", Some(b"overlay_a_val\0")),
        ("/chosen/first_overlay", c"second_overlay_a_property", Some(b"second_overlay_a_val\0")),
    ];

    // Expected FDT properties provided by `dtb_b`.
    const EXPECTED_DTB_PROPS_B: &[(&str, &CStr, Option<&[u8]>)] =
        &[("/chosen", c"dtb_slot", Some(b"b\0"))];

    // Expected FDT properties aplied by `dtbo_b`.
    const EXPECTED_DTBO_PROPS_B: &[(&str, &CStr, Option<&[u8]>)] = &[
        ("/chosen/first_overlay", c"overlay_b_property", Some(b"overlay_b_val\0")),
        ("/chosen/first_overlay", c"second_overlay_b_property", Some(b"second_overlay_b_val\0")),
    ];

    // Expected FDT properties provided by `boot` or `vendor_boot`.
    const EXPECTED_FDT_PROPS: &[(&str, &CStr, Option<&[u8]>)] =
        &[("/chosen", c"builtin", Some(&[1]))];

    /// Reads a data file under libgbl/testdata/
    pub(crate) fn read_test_data(file: impl AsRef<str>) -> Vec<u8> {
        println!("reading file: {}", file.as_ref());
        fs::read(Path::new(format!("{TEST_DATA_PATH}/{}", file.as_ref()).as_str())).unwrap()
    }

    /// Reads a data file as string under libgbl/testdata/
    pub(crate) fn read_test_data_as_str(file: impl AsRef<str>) -> String {
        fs::read_to_string(Path::new(format!("{TEST_DATA_PATH}/{}", file.as_ref()).as_str()))
            .unwrap()
    }

    /// Generates a readable string for a bootconfig bytes.
    pub(crate) fn dump_bootconfig(data: &[u8]) -> String {
        let s = data.iter().map(|v| escape_default(*v).to_string()).collect::<Vec<_>>().concat();
        let s = s.split("\\\\").collect::<Vec<_>>().join("\\");
        s.split("\\n").collect::<Vec<_>>().join("\n")
    }

    /// A helper for assert checking ramdisk binary and bootconfig separately.
    pub(crate) fn check_ramdisk(ramdisk: &[u8], expected_bin: &[u8], expected_bootconfig: &[u8]) {
        let (ramdisk, bootconfig) = ramdisk.split_at(expected_bin.len());
        assert_eq!(ramdisk, expected_bin);
        assert_eq!(
            bootconfig,
            expected_bootconfig,
            "\nexpect: \n{}\nactual: \n{}\n",
            dump_bootconfig(expected_bootconfig),
            dump_bootconfig(bootconfig),
        );
    }

    /// A helper for generating avb bootconfig with the given parameters.
    pub(crate) struct AvbResultBootconfigBuilder {
        vbmeta_size: usize,
        digest: String,
        partition_digests: BTreeMap<String, String>,
        public_key_digest: String,
        color: BootStateColor,
        unlocked: bool,
        extra: String,
    }

    impl AvbResultBootconfigBuilder {
        pub(crate) fn new() -> Self {
            Self {
                vbmeta_size: 0,
                digest: String::new(),
                partition_digests: BTreeMap::new(),
                public_key_digest: String::new(),
                color: BootStateColor::Green,
                unlocked: false,
                extra: String::new(),
            }
        }

        pub(crate) fn vbmeta_size(mut self, size: usize) -> Self {
            self.vbmeta_size = size;
            self
        }

        pub(crate) fn digest(mut self, digest: impl Into<String>) -> Self {
            self.digest = digest.into();
            self
        }

        pub(crate) fn partition_digest(mut self, name: &str, digest: impl Into<String>) -> Self {
            self.partition_digests.insert(name.into(), digest.into());
            self
        }

        pub(crate) fn public_key_digest(mut self, pk_digest: impl Into<String>) -> Self {
            self.public_key_digest = pk_digest.into();
            self
        }

        pub(crate) fn color(mut self, color: BootStateColor) -> Self {
            self.color = color;
            self
        }

        pub(crate) fn unlocked(mut self, unlocked: bool) -> Self {
            self.unlocked = unlocked;
            self
        }

        pub(crate) fn extra(mut self, extra: impl Into<String>) -> Self {
            self.extra += &extra.into();
            self
        }

        pub(crate) fn build_string(self) -> String {
            let device_state = match self.unlocked {
                true => "unlocked",
                false => "locked",
            };

            let mut boot_digests = String::new();
            for (k, v) in self.partition_digests.iter() {
                boot_digests += &format!("androidboot.vbmeta.{k}.hash_alg=sha256\n");
                boot_digests += &format!("androidboot.vbmeta.{k}.digest={v}\n");
            }

            format!(
                "androidboot.vbmeta.device=PARTUUID=00000000-0000-0000-0000-000000000000
androidboot.vbmeta.public_key_digest={}
androidboot.vbmeta.avb_version=1.3
androidboot.vbmeta.device_state={}
androidboot.vbmeta.hash_alg=sha512
androidboot.vbmeta.size={}
androidboot.vbmeta.digest={}
androidboot.vbmeta.invalidate_on_error=yes
androidboot.veritymode=enforcing
{}androidboot.verifiedbootstate={}
{}",
                self.public_key_digest,
                device_state,
                self.vbmeta_size,
                self.digest,
                boot_digests.as_str(),
                self.color,
                self.extra
            )
        }

        pub(crate) fn build(self) -> Vec<u8> {
            make_bootconfig(self.build_string())
        }
    }

    // A helper for generating expected bootconfig.
    pub(crate) fn make_bootconfig(bootconfig: impl AsRef<str>) -> Vec<u8> {
        let bootconfig = bootconfig.as_ref();
        let mut buffer = vec![0u8; bootconfig.len() + BOOTCONFIG_TRAILER_SIZE];
        let mut res = BootConfigBuilder::new(&mut buffer).unwrap();
        res.add_with(|_, out| {
            out[..bootconfig.len()].clone_from_slice(bootconfig.as_bytes());
            Ok(bootconfig.as_bytes().len())
        })
        .unwrap();
        res.config_bytes().to_vec()
    }

    /// Helper for generating expected bootconfig after load and verification.
    ///
    /// # Args
    ///
    /// * `vbmeta_file``: The test file name for the target vbmeta data.
    /// * `unlocked`: True if unlocked mode.
    /// * `color`: The expected boot state color.
    /// * `slot`: The expected slot.
    /// * `vendor_config:` The expected vendor_boot config.
    /// * `fixup_config`: The expected fixup config by GblOps.
    fn make_expected_bootconfig(
        partitions: &[(String, String)],
        vbmeta_file: &str,
        unlocked: bool,
        color: BootStateColor,
        slot: char,
        vendor_config: &str,
        fixup_config: &str,
    ) -> Vec<u8> {
        let vbmeta_file = Path::new(vbmeta_file);
        let vbmeta_digest = vbmeta_file.with_extension("digest.txt");
        let vbmeta_digest = vbmeta_digest.to_str().unwrap();
        let mut builder = AvbResultBootconfigBuilder::new()
            .vbmeta_size(read_test_data(vbmeta_file.to_str().unwrap()).len())
            .digest(read_test_data_as_str(vbmeta_digest))
            .public_key_digest(TEST_PUBLIC_KEY_DIGEST)
            .unlocked(unlocked)
            .color(color)
            .extra("androidboot.force_normal_boot=1\n")
            .extra(format!("androidboot.slot_suffix=_{slot}\n"))
            .extra("androidboot.gbl.version=0\n")
            .extra(format!("androidboot.gbl.build_number={BUILD_NUMBER}\n"))
            .extra(vendor_config)
            .extra(fixup_config);
        for (part, _) in partitions {
            let slotless = part.strip_suffix(&format!("_{slot}")).unwrap_or(part).to_string();
            let digest = vbmeta_file.with_extension(format!("{slotless}.digest.txt"));
            let digest = digest.to_str().unwrap();
            if Path::new(format!("{TEST_DATA_PATH}/{}", digest).as_str()).exists() {
                builder.partition_digests.insert(slotless, read_test_data_as_str(digest));
            }
        }
        builder.build()
    }

    /// Converts bootconfig to bootargs
    fn bootconfig_to_bootarg(bootconfig: &[u8]) -> String {
        let s = bootconfig.split_last_chunk::<BOOTCONFIG_TRAILER_SIZE>().unwrap().0;
        from_utf8(s).unwrap().split('\n').filter(|v| !v.is_empty()).collect::<Vec<_>>().join(" ")
    }

    /// Tests `android_load_verify_fixup` succeeds with the given setup.
    ///
    /// # Args
    ///
    /// * `slot_nr`: Slot number.
    /// * `partitions`: Partition data for disk.
    /// * `preloaded`: Preloaded partitions.
    /// * `unlock`: Unlock state.
    /// * `rollback_idx`: Rollback index at location TEST_ROLLBACK_INDEX_LOCATION.
    /// * `expected_kernel`: Expected loaded kernel.
    /// * `expected_ramdisk`: Expected loaded ramdisk.
    /// * `expected_bootconfig`: Expected fixed-up bootconfig.
    /// * `expected_bootargs`: Expected fixed-up bootargs.
    /// * `expected_fdt_property`: Expected fixed-up FDT properties.
    fn test_android_load_verify_fixup_internal<'a>(
        slot_nr: u8,
        partitions: &[(String, String)],
        unlock: bool,
        rollback_idx: u64,
        load_buffer: LoadBuffer<'_>,
        expected_kernel: &[u8],
        expected_ramdisk: &[u8],
        expected_bootconfig: &[u8],
        expected_bootargs: &str,
        expected_fdt_property: &[(&str, &CStr, Option<&[u8]>)],
    ) {
        let mut storage = FakeGblOpsStorage::default();
        let partitions = partitions.iter().map(|(l, r)| (CString::new(l.clone()).unwrap(), r));
        for (part, file) in partitions.filter(|(_, f)| !f.is_empty()) {
            storage.add_raw_device(&part, read_test_data(file));
        }
        let mut ops = FakeGblOps::new(&storage);
        let slot_suffix = char::from_u32('a' as u32 + slot_nr as u32).unwrap();
        ops.current_slot = Some(Ok(slot(slot_suffix)));
        ops.avb_ops.unlock_state = Ok(unlock);
        ops.avb_ops.rollbacks = HashMap::from([(TEST_ROLLBACK_INDEX_LOCATION, Ok(rollback_idx))]);
        let mut out_color = None;
        let mut handler = |color,
                           _: Option<&CStr>,
                           _: Option<&[u8]>,
                           _: Option<&[u8]>,
                           _: Option<&[u8]>,
                           _: Option<&[u8]>,
                           _: Option<&[u8]>,
                           _: Option<&[u8]>| {
            out_color = Some(color);
            Ok(())
        };
        ops.avb_handle_verification_result = Some(&mut handler);
        ops.avb_key_validation_status = Some(Ok(KeyValidationStatus::Valid));

        let (ramdisk, fdt, kernel, _) =
            android_load_verify_fixup(&mut ops, slot_nr, false, load_buffer).unwrap();
        assert_eq!(kernel, expected_kernel);
        check_ramdisk(ramdisk, expected_ramdisk, expected_bootconfig);

        let fdt = Fdt::new(fdt).unwrap();
        // "linux,initrd-start/end" are updated.
        assert_eq!(
            fdt.get_property("/chosen", c"linux,initrd-start").unwrap(),
            (ramdisk.as_ptr() as usize).to_be_bytes(),
        );
        assert_eq!(
            fdt.get_property("/chosen", c"linux,initrd-end").unwrap(),
            (ramdisk.as_ptr() as usize + ramdisk.len()).to_be_bytes(),
        );

        // Fixup is appended by TestOps.
        let expected_bootargs = format!("{expected_bootargs} fixup");

        // Commandlines are updated.
        assert_eq!(
            CStr::from_bytes_until_nul(fdt.get_property("/chosen", c"bootargs").unwrap()).unwrap(),
            CString::new(expected_bootargs).unwrap().as_c_str(),
        );

        // Fixup is applied.
        assert_eq!(
            fdt.get_property("/chosen", FakeGblOps::TEST_CUSTOM_FDT_FIXUP_PROP).unwrap(),
            FakeGblOps::GBL_TEST_FDT_FIXUP
        );

        // Other FDT properties are as expected.
        for (path, property, res) in expected_fdt_property {
            assert_eq!(
                fdt.get_property(&path, &property).ok(),
                res.clone(),
                "{path}:{property:?} value doesn't match"
            );
        }
    }

    /// Helper for testing `android_load_verify_fixup` given a partition layout and target slot
    /// using both monolithic and desinated load buffer.
    fn test_android_load_verify_fixup(
        slot_nr: u8,
        partitions: &[(String, String)],
        unlock: bool,
        rollback_idx: u64,
        expected_kernel: &[u8],
        expected_ramdisk: &[u8],
        expected_bootconfig: &[u8],
        expected_bootargs: &str,
        expected_fdt_property: &[(&str, &CStr, Option<&[u8]>)],
    ) {
        // Tests loading using monolithic buffer.
        println!("Test loading with monolithic buffer");
        let mut load_buffer = AlignedBuffer::new(64 * 1024 * 1024, KERNEL_ALIGNMENT);
        let monolithic = LoadBuffer::Monolithic(&mut load_buffer[..]);
        test_android_load_verify_fixup_internal(
            slot_nr,
            partitions,
            unlock,
            rollback_idx,
            monolithic,
            expected_kernel,
            expected_ramdisk,
            expected_bootconfig,
            expected_bootargs,
            expected_fdt_property,
        );

        // Tests loading using separate buffer for kernel/ramdisk/fdt;
        println!("Test loading with desinated buffer");
        let kernel = &mut AlignedBuffer::new(64 * 1024 * 1024, KERNEL_ALIGNMENT);
        let ramdisk = &mut AlignedBuffer::new(8 * 1024 * 1024, KERNEL_ALIGNMENT);
        let fdt = &mut AlignedBuffer::new(1 * 1024 * 1024, FDT_ALIGNMENT);
        let desinated = LoadBuffer::Designated { kernel, ramdisk, fdt };
        test_android_load_verify_fixup_internal(
            slot_nr,
            partitions,
            unlock,
            rollback_idx,
            desinated,
            expected_kernel,
            expected_ramdisk,
            expected_bootconfig,
            expected_bootargs,
            expected_fdt_property,
        );
    }

    /// Helper for testing that `android_load_verify_fixup` succeeds for the given partition setup
    /// in various locked/unlocked mode.
    fn test_android_load_verify_fixup_success(
        slot: char,
        partitions: &[(String, String)],
        vbmeta: &str,
        expected_kernel: &[u8],
        expected_ramdisk: &[u8],
        expected_vendor_bootconfig: &str,
        expected_bootargs: &str,
        expected_fdt_property: &[(&str, &CStr, Option<&[u8]>)],
        bootconfig_supported: bool,
    ) {
        let mut partitions = partitions.to_vec();
        partitions.push((format!("vbmeta_{slot}"), vbmeta.into()));
        let test_common = |unlock, color, rollback_idx| {
            let expected_bootconfig = make_expected_bootconfig(
                &partitions,
                vbmeta,
                unlock,
                color,
                slot,
                expected_vendor_bootconfig,
                FakeGblOps::GBL_TEST_BOOTCONFIG,
            );
            let expected_bootargs = match &bootconfig_supported {
                true => expected_bootargs.to_string(),
                _ => format!("{expected_bootargs} {}", bootconfig_to_bootarg(&expected_bootconfig)),
            };

            test_android_load_verify_fixup(
                (u64::from(slot) - ('a' as u64)).try_into().unwrap(),
                &partitions,
                unlock,
                rollback_idx,
                expected_kernel,
                expected_ramdisk,
                &expected_bootconfig,
                &expected_bootargs,
                expected_fdt_property,
            );
        };
        // AVB verification passes in locked mode.
        println!("\n---sub test: AVB passes, locked mode---\n");
        test_common(false, BootStateColor::Green, 0);
        // AVB verification passes in unlocked mode.
        println!("\n---sub test: AVB passes, unlocked mode---\n");
        test_common(true, BootStateColor::Orange, 0);
        println!("\n---sub test: AVB failed, unlocked mode---\n");
        // Causes rollback protection failure. Tests that in unlocked mode, images will be loaded
        // as usual.
        test_common(true, BootStateColor::Orange, 3);
    }

    const EXPECTED_V2_CMDLINE: &str = "existing_arg_1=existing_val_1 existing_arg_2=existing_val_2 cmd_key_1=cmd_val_1,cmd_key_2=cmd_val_2";

    /// Helper for testing `android_load_verify_fixup` for v2 boot image or lower.
    fn test_android_load_verify_fixup_v2_or_lower(
        ver: u8,
        slot: char,
        additional_parts: &[(&str, &str)],
        additional_expected_fdt_properties: &[(&str, &CStr, Option<&[u8]>)],
    ) {
        let vbmeta_file = format!("vbmeta_v{ver}_{slot}.img");
        let mut parts = vec![(format!("boot_{slot}"), format!("boot_v{ver}_{slot}.img"))];
        for (part, file) in additional_parts.iter().cloned() {
            parts.push((part.into(), file.into()));
        }
        test_android_load_verify_fixup_success(
            slot,
            &parts,
            &vbmeta_file,
            &read_test_data(format!("kernel_{slot}.img")),
            &read_test_data(format!("generic_ramdisk_{slot}.img")),
            "",
            EXPECTED_V2_CMDLINE,
            additional_expected_fdt_properties,
            false,
        )
    }

    #[test]
    fn test_android_load_verify_fixup_v0_slot_a() {
        // V0 image doesn't have built-in dtb. We need to provide from dtb partition.
        let parts = &[("dtb_a", "dtb_a.img")];
        test_android_load_verify_fixup_v2_or_lower(0, 'a', parts, EXPECTED_DTB_PROPS_A);
    }

    #[test]
    fn test_android_load_verify_fixup_v0_dtbo_slot_a() {
        let parts = &[("dtbo_a", "dtbo_a.img"), ("dtb_a", "dtb_a.img")];
        let fdt_prop = Vec::from([EXPECTED_DTB_PROPS_A, EXPECTED_DTBO_PROPS_A].concat());
        test_android_load_verify_fixup_v2_or_lower(0, 'a', parts, &fdt_prop);
    }

    #[test]
    fn test_android_load_verify_fixup_v0_slot_b() {
        let parts = &[("dtb_b", "dtb_b.img")];
        test_android_load_verify_fixup_v2_or_lower(0, 'b', parts, EXPECTED_DTB_PROPS_B);
    }

    #[test]
    fn test_android_load_verify_fixup_v0_dtbo_slot_b() {
        let parts = &[("dtbo_b", "dtbo_b.img"), ("dtb_b", "dtb_b.img")];
        let fdt_prop = Vec::from([EXPECTED_DTB_PROPS_B, EXPECTED_DTBO_PROPS_B].concat());
        test_android_load_verify_fixup_v2_or_lower(0, 'b', parts, &fdt_prop);
    }

    #[test]
    fn test_android_load_verify_fixup_v1_slot_a() {
        // V1 image doesn't have built-in dtb. We need to provide from dtb partition.
        let parts = &[("dtb_a", "dtb_a.img")];
        test_android_load_verify_fixup_v2_or_lower(1, 'a', parts, EXPECTED_DTB_PROPS_A);
    }

    #[test]
    fn test_android_load_verify_fixup_v1_dtbo_slot_a() {
        let parts = &[("dtbo_a", "dtbo_a.img"), ("dtb_a", "dtb_a.img")];
        let fdt_prop = Vec::from([EXPECTED_DTB_PROPS_A, EXPECTED_DTBO_PROPS_A].concat());
        test_android_load_verify_fixup_v2_or_lower(1, 'a', parts, &fdt_prop);
    }

    #[test]
    fn test_android_load_verify_fixup_v1_slot_b() {
        let parts = &[("dtb_b", "dtb_b.img")];
        test_android_load_verify_fixup_v2_or_lower(1, 'b', parts, EXPECTED_DTB_PROPS_B);
    }

    #[test]
    fn test_android_load_verify_fixup_v1_dtbo_slot_b() {
        let parts = &[("dtbo_b", "dtbo_b.img"), ("dtb_b", "dtb_b.img")];
        let fdt_prop = Vec::from([EXPECTED_DTB_PROPS_B, EXPECTED_DTBO_PROPS_B].concat());
        test_android_load_verify_fixup_v2_or_lower(1, 'b', parts, &fdt_prop);
    }

    #[test]
    fn test_android_load_verify_fixup_v2_slot_a() {
        // V2 image has built-in dtb. We don't need to provide custom device tree.
        test_android_load_verify_fixup_v2_or_lower(2, 'a', &[], EXPECTED_FDT_PROPS);
    }

    #[test]
    fn test_android_load_verify_fixup_v2_dtbo_slot_a() {
        let parts = &[("dtbo_a".into(), "dtbo_a.img".into())];
        let fdt_prop = Vec::from([EXPECTED_FDT_PROPS, EXPECTED_DTBO_PROPS_A].concat());
        test_android_load_verify_fixup_v2_or_lower(2, 'a', parts, &fdt_prop);
    }

    #[test]
    fn test_android_load_verify_fixup_v2_slot_b() {
        test_android_load_verify_fixup_v2_or_lower(2, 'b', &[], EXPECTED_FDT_PROPS);
    }

    #[test]
    fn test_android_load_verify_fixup_v2_dtbo_slot_b() {
        let parts = &[("dtbo_b".into(), "dtbo_b.img".into())];
        let fdt_prop = Vec::from([EXPECTED_FDT_PROPS, EXPECTED_DTBO_PROPS_B].concat());
        test_android_load_verify_fixup_v2_or_lower(2, 'b', parts, &fdt_prop);
    }

    /// Returns the expected ramdisk for a slotted v3/v4 image in this test module.
    fn expected_v3_v4_ramdisk(slot: char) -> Vec<u8> {
        [
            read_test_data(format!("vendor_ramdisk_{slot}.img")),
            read_test_data(format!("generic_ramdisk_{slot}.img")),
        ]
        .concat()
    }

    const EXPECTED_V3_V4_CMDLINE: &str = "existing_arg_1=existing_val_1 existing_arg_2=existing_val_2 cmd_key_1=cmd_val_1,cmd_key_2=cmd_val_2 cmd_vendor_key_1=cmd_vendor_val_1,cmd_vendor_key_2=cmd_vendor_val_2";

    /// Common helper for testing `android_load_verify_fixup` for v3/v4 boot image.
    fn test_android_load_verify_fixup_v3_or_v4(
        slot: char,
        partitions: &[(String, String)],
        vbmeta_file: &str,
        expected_vendor_bootconfig: &str,
        additional_expected_fdt_properties: &[(&str, &CStr, Option<&[u8]>)],
        bootconfig_supported: bool,
    ) {
        test_android_load_verify_fixup_success(
            slot,
            partitions,
            vbmeta_file,
            &read_test_data(format!("kernel_{slot}.img")),
            &expected_v3_v4_ramdisk(slot),
            expected_vendor_bootconfig,
            EXPECTED_V3_V4_CMDLINE,
            additional_expected_fdt_properties,
            bootconfig_supported,
        )
    }

    /// Helper for testing `android_load_verify_fixup` for v3/v4 boot image without init_boot.
    fn test_android_load_verify_fixup_v3_or_v4_no_init_boot(
        boot_ver: u32,
        vendor_ver: u32,
        slot: char,
        expected_vendor_bootconfig: &str,
        additional_parts: &[(String, String)],
        additional_expected_fdt_properties: &[(&str, &CStr, Option<&[u8]>)],
    ) {
        let vbmeta = format!("vbmeta_v{boot_ver}_v{vendor_ver}_{slot}.img");
        let mut parts = vec![
            (format!("boot_{slot}"), format!("boot_v{boot_ver}_{slot}.img")),
            (format!("vendor_boot_{slot}"), format!("vendor_boot_v{vendor_ver}_{slot}.img")),
        ];
        parts.extend_from_slice(additional_parts);
        test_android_load_verify_fixup_v3_or_v4(
            slot,
            &parts,
            &vbmeta,
            expected_vendor_bootconfig,
            additional_expected_fdt_properties,
            boot_ver > 3 || vendor_ver > 3,
        );
    }

    #[test]
    fn test_android_load_verify_fixup_v3_v3_no_init_boot_slot_a() {
        test_android_load_verify_fixup_v3_or_v4_no_init_boot(
            3,
            3,
            'a',
            "",
            &[],
            EXPECTED_FDT_PROPS,
        );
    }

    #[test]
    fn test_android_load_verify_fixup_v3_v3_no_init_boot_dtbo_slot_a() {
        let parts = &[("dtbo_a".into(), "dtbo_a.img".into())];
        let fdt_prop = Vec::from([EXPECTED_FDT_PROPS, EXPECTED_DTBO_PROPS_A].concat());
        test_android_load_verify_fixup_v3_or_v4_no_init_boot(3, 3, 'a', "", parts, &fdt_prop);
    }

    #[test]
    fn test_android_load_verify_fixup_v3_v3_no_init_boot_slot_b() {
        test_android_load_verify_fixup_v3_or_v4_no_init_boot(
            3,
            3,
            'a',
            "",
            &[],
            EXPECTED_FDT_PROPS,
        );
    }

    #[test]
    fn test_android_load_verify_fixup_v3_v3_no_init_boot_dtbo_slot_b() {
        let parts = &[("dtbo_b".into(), "dtbo_b.img".into())];
        let fdt_prop = Vec::from([EXPECTED_FDT_PROPS, EXPECTED_DTBO_PROPS_B].concat());
        test_android_load_verify_fixup_v3_or_v4_no_init_boot(3, 3, 'b', "", parts, &fdt_prop);
    }

    #[test]
    fn test_android_load_verify_fixup_v4_v3_no_init_boot_slot_a() {
        test_android_load_verify_fixup_v3_or_v4_no_init_boot(
            4,
            3,
            'a',
            "",
            &[],
            EXPECTED_FDT_PROPS,
        );
    }

    #[test]
    fn test_android_load_verify_fixup_v4_v3_no_init_boot_dtbo_slot_a() {
        let parts = &[("dtbo_a".into(), "dtbo_a.img".into())];
        let fdt_prop = Vec::from([EXPECTED_FDT_PROPS, EXPECTED_DTBO_PROPS_A].concat());
        test_android_load_verify_fixup_v3_or_v4_no_init_boot(4, 3, 'a', "", parts, &fdt_prop);
    }

    #[test]
    fn test_android_load_verify_fixup_v4_v3_no_init_boot_slot_b() {
        test_android_load_verify_fixup_v3_or_v4_no_init_boot(
            4,
            3,
            'a',
            "",
            &[],
            EXPECTED_FDT_PROPS,
        );
    }

    #[test]
    fn test_android_load_verify_fixup_v4_v3_no_init_boot_dtbo_slot_b() {
        let parts = &[("dtbo_b".into(), "dtbo_b.img".into())];
        let fdt_prop = Vec::from([EXPECTED_FDT_PROPS, EXPECTED_DTBO_PROPS_B].concat());
        test_android_load_verify_fixup_v3_or_v4_no_init_boot(4, 3, 'b', "", parts, &fdt_prop);
    }

    #[test]
    fn test_android_load_verify_fixup_v3_v4_no_init_boot_slot_a() {
        let config = TEST_VENDOR_BOOTCONFIG;
        test_android_load_verify_fixup_v3_or_v4_no_init_boot(
            3,
            4,
            'a',
            config,
            &[],
            EXPECTED_FDT_PROPS,
        );
    }

    #[test]
    fn test_android_load_verify_fixup_v3_v4_no_init_boot_dtbo_slot_a() {
        let parts = &[("dtbo_a".into(), "dtbo_a.img".into())];
        let config = TEST_VENDOR_BOOTCONFIG;
        let fdt_prop = Vec::from([EXPECTED_FDT_PROPS, EXPECTED_DTBO_PROPS_A].concat());
        test_android_load_verify_fixup_v3_or_v4_no_init_boot(3, 4, 'a', config, parts, &fdt_prop);
    }

    #[test]
    fn test_android_load_verify_fixup_v3_v4_no_init_boot_slot_b() {
        let config = TEST_VENDOR_BOOTCONFIG;
        test_android_load_verify_fixup_v3_or_v4_no_init_boot(
            3,
            4,
            'a',
            config,
            &[],
            EXPECTED_FDT_PROPS,
        );
    }

    #[test]
    fn test_android_load_verify_fixup_v3_v4_no_init_boot_dtbo_slot_b() {
        let parts = &[("dtbo_b".into(), "dtbo_b.img".into())];
        let config = TEST_VENDOR_BOOTCONFIG;
        let fdt_prop = Vec::from([EXPECTED_FDT_PROPS, EXPECTED_DTBO_PROPS_B].concat());
        test_android_load_verify_fixup_v3_or_v4_no_init_boot(3, 4, 'b', config, parts, &fdt_prop);
    }

    #[test]
    fn test_android_load_verify_fixup_v4_v4_no_init_boot_slot_a() {
        let config = TEST_VENDOR_BOOTCONFIG;
        test_android_load_verify_fixup_v3_or_v4_no_init_boot(
            4,
            4,
            'a',
            config,
            &[],
            EXPECTED_FDT_PROPS,
        );
    }

    #[test]
    fn test_android_load_verify_fixup_v4_v4_no_init_boot_dtbo_slot_a() {
        let parts = &[("dtbo_a".into(), "dtbo_a.img".into())];
        let config = TEST_VENDOR_BOOTCONFIG;
        let fdt_prop = Vec::from([EXPECTED_FDT_PROPS, EXPECTED_DTBO_PROPS_A].concat());
        test_android_load_verify_fixup_v3_or_v4_no_init_boot(4, 4, 'a', config, parts, &fdt_prop);
    }

    #[test]
    fn test_android_load_verify_fixup_v4_v4_no_init_boot_slot_b() {
        let config = TEST_VENDOR_BOOTCONFIG;
        test_android_load_verify_fixup_v3_or_v4_no_init_boot(
            4,
            4,
            'a',
            config,
            &[],
            EXPECTED_FDT_PROPS,
        );
    }

    #[test]
    fn test_android_load_verify_fixup_v4_v4_no_init_boot_dtbo_slot_b() {
        let parts = &[("dtbo_b".into(), "dtbo_b.img".into())];
        let config = TEST_VENDOR_BOOTCONFIG;
        let fdt_prop = Vec::from([EXPECTED_FDT_PROPS, EXPECTED_DTBO_PROPS_B].concat());
        test_android_load_verify_fixup_v3_or_v4_no_init_boot(4, 4, 'b', config, parts, &fdt_prop);
    }

    /// Helper for testing `android_load_verify_fixup` with dttable vendor_boot
    fn test_android_load_verify_fixup_v4_vendor_boot_dttable(
        slot: char,
        expected_vendor_bootconfig: &str,
        additional_parts: &[(String, String)],
        additional_expected_fdt_properties: &[(&str, &CStr, Option<&[u8]>)],
    ) {
        let vbmeta = format!("vbmeta_v4_dttable_{slot}.img");
        let mut parts = vec![
            (format!("boot_{slot}"), format!("boot_v4_{slot}.img")),
            (format!("vendor_boot_{slot}"), format!("vendor_boot_v4_dttable_{slot}.img")),
        ];
        parts.extend_from_slice(additional_parts);
        test_android_load_verify_fixup_v3_or_v4(
            slot,
            &parts,
            &vbmeta,
            expected_vendor_bootconfig,
            additional_expected_fdt_properties,
            true,
        );
    }

    #[test]
    fn test_android_load_verify_fixup_v4_v4_no_init_boot_slot_dttable_vendor_boot_a() {
        let config = TEST_VENDOR_BOOTCONFIG;
        test_android_load_verify_fixup_v4_vendor_boot_dttable('a', config, &[], EXPECTED_FDT_PROPS);
    }

    #[test]
    fn test_android_load_verify_fixup_v4_v4_no_init_boot_slot_dttable_vendor_boot_b() {
        let config = TEST_VENDOR_BOOTCONFIG;
        test_android_load_verify_fixup_v4_vendor_boot_dttable('b', config, &[], EXPECTED_FDT_PROPS);
    }

    /// Helper for testing `android_load_verify_fixup` for v3/v4 boot image with init_boot.
    fn test_android_load_verify_fixup_v3_or_v4_init_boot(
        boot_ver: u32,
        vendor_ver: u32,
        slot: char,
        expected_vendor_bootconfig: &str,
        additional_parts: &[(String, String)],
        additional_expected_fdt_properties: &[(&str, &CStr, Option<&[u8]>)],
    ) {
        let vbmeta = format!("vbmeta_v{boot_ver}_v{vendor_ver}_init_boot_{slot}.img");
        let mut parts = vec![
            (format!("boot_{slot}"), format!("boot_no_ramdisk_v{boot_ver}_{slot}.img")),
            (format!("vendor_boot_{slot}"), format!("vendor_boot_v{vendor_ver}_{slot}.img")),
            (format!("init_boot_{slot}"), format!("init_boot_{slot}.img")),
        ];
        parts.extend_from_slice(additional_parts);
        test_android_load_verify_fixup_v3_or_v4(
            slot,
            &parts,
            &vbmeta,
            expected_vendor_bootconfig,
            additional_expected_fdt_properties,
            true, // init_boot implies Android 13+.
        );
    }

    #[test]
    fn test_android_load_verify_fixup_v3_v3_init_boot_slot_a() {
        test_android_load_verify_fixup_v3_or_v4_init_boot(3, 3, 'a', "", &[], EXPECTED_FDT_PROPS);
    }

    #[test]
    fn test_android_load_verify_fixup_v3_v3_init_boot_dtbo_slot_a() {
        let parts = &[("dtbo_a".into(), "dtbo_a.img".into())];
        let fdt_prop = Vec::from([EXPECTED_FDT_PROPS, EXPECTED_DTBO_PROPS_A].concat());
        test_android_load_verify_fixup_v3_or_v4_init_boot(3, 3, 'a', "", parts, &fdt_prop);
    }

    #[test]
    fn test_android_load_verify_fixup_v3_v3_init_boot_slot_b() {
        test_android_load_verify_fixup_v3_or_v4_init_boot(3, 3, 'a', "", &[], EXPECTED_FDT_PROPS);
    }

    #[test]
    fn test_android_load_verify_fixup_v3_v3_init_boot_dtbo_slot_b() {
        let parts = &[("dtbo_b".into(), "dtbo_b.img".into())];
        let fdt_prop = Vec::from([EXPECTED_FDT_PROPS, EXPECTED_DTBO_PROPS_B].concat());
        test_android_load_verify_fixup_v3_or_v4_init_boot(3, 3, 'b', "", parts, &fdt_prop);
    }

    #[test]
    fn test_android_load_verify_fixup_v4_v3_init_boot_slot_a() {
        test_android_load_verify_fixup_v3_or_v4_init_boot(4, 3, 'a', "", &[], EXPECTED_FDT_PROPS);
    }

    #[test]
    fn test_android_load_verify_fixup_v4_v3_init_boot_dtbo_slot_a() {
        let parts = &[("dtbo_a".into(), "dtbo_a.img".into())];
        let fdt_prop = Vec::from([EXPECTED_FDT_PROPS, EXPECTED_DTBO_PROPS_A].concat());
        test_android_load_verify_fixup_v3_or_v4_init_boot(4, 3, 'a', "", parts, &fdt_prop);
    }

    #[test]
    fn test_android_load_verify_fixup_v4_v3_init_boot_slot_b() {
        test_android_load_verify_fixup_v3_or_v4_init_boot(4, 3, 'a', "", &[], EXPECTED_FDT_PROPS);
    }

    #[test]
    fn test_android_load_verify_fixup_v4_v3_init_boot_dtbo_slot_b() {
        let parts = &[("dtbo_b".into(), "dtbo_b.img".into())];
        let fdt_prop = Vec::from([EXPECTED_FDT_PROPS, EXPECTED_DTBO_PROPS_B].concat());
        test_android_load_verify_fixup_v3_or_v4_init_boot(4, 3, 'b', "", parts, &fdt_prop);
    }

    #[test]
    fn test_android_load_verify_fixup_v3_v4_init_boot_slot_a() {
        let config = TEST_VENDOR_BOOTCONFIG;
        test_android_load_verify_fixup_v3_or_v4_init_boot(
            3,
            4,
            'a',
            config,
            &[],
            EXPECTED_FDT_PROPS,
        );
    }

    #[test]
    fn test_android_load_verify_fixup_v3_v4_init_boot_dtbo_slot_a() {
        let parts = &[("dtbo_a".into(), "dtbo_a.img".into())];
        let config = TEST_VENDOR_BOOTCONFIG;
        let fdt_prop = Vec::from([EXPECTED_FDT_PROPS, EXPECTED_DTBO_PROPS_A].concat());
        test_android_load_verify_fixup_v3_or_v4_init_boot(3, 4, 'a', config, parts, &fdt_prop);
    }

    #[test]
    fn test_android_load_verify_fixup_v3_v4_init_boot_slot_b() {
        let config = TEST_VENDOR_BOOTCONFIG;
        test_android_load_verify_fixup_v3_or_v4_init_boot(
            3,
            4,
            'a',
            config,
            &[],
            EXPECTED_FDT_PROPS,
        );
    }

    #[test]
    fn test_android_load_verify_fixup_v3_v4_init_boot_dtbo_slot_b() {
        let parts = &[("dtbo_b".into(), "dtbo_b.img".into())];
        let config = TEST_VENDOR_BOOTCONFIG;
        let fdt_prop = Vec::from([EXPECTED_FDT_PROPS, EXPECTED_DTBO_PROPS_B].concat());
        test_android_load_verify_fixup_v3_or_v4_init_boot(3, 4, 'b', config, parts, &fdt_prop);
    }

    #[test]
    fn test_android_load_verify_fixup_v4_v4_init_boot_slot_a() {
        let config = TEST_VENDOR_BOOTCONFIG;
        test_android_load_verify_fixup_v3_or_v4_init_boot(
            4,
            4,
            'a',
            config,
            &[],
            EXPECTED_FDT_PROPS,
        );
    }

    #[test]
    fn test_android_load_verify_fixup_v4_v4_init_boot_dtbo_slot_a() {
        let parts = &[("dtbo_a".into(), "dtbo_a.img".into())];
        let config = TEST_VENDOR_BOOTCONFIG;
        let fdt_prop = Vec::from([EXPECTED_FDT_PROPS, EXPECTED_DTBO_PROPS_A].concat());
        test_android_load_verify_fixup_v3_or_v4_init_boot(4, 4, 'a', config, parts, &fdt_prop);
    }

    #[test]
    fn test_android_load_verify_fixup_v4_v4_init_boot_slot_b() {
        let config = TEST_VENDOR_BOOTCONFIG;
        test_android_load_verify_fixup_v3_or_v4_init_boot(
            4,
            4,
            'a',
            config,
            &[],
            EXPECTED_FDT_PROPS,
        );
    }

    #[test]
    fn test_android_load_verify_fixup_v4_v4_init_boot_dtbo_slot_b() {
        let parts = &[("dtbo_b".into(), "dtbo_b.img".into())];
        let config = TEST_VENDOR_BOOTCONFIG;
        let fdt_prop = Vec::from([EXPECTED_FDT_PROPS, EXPECTED_DTBO_PROPS_B].concat());
        test_android_load_verify_fixup_v3_or_v4_init_boot(4, 4, 'b', config, parts, &fdt_prop);
    }

    /// Helper for testing v4 boot image with different kernel compression.
    fn test_android_load_verify_boot_v4_compression_slot(compression: &str) {
        let vbmeta = format!("vbmeta_v4_{compression}_a.img");
        let parts = vec![
            (format!("boot_a"), format!("boot_v4_{compression}_a.img")),
            (format!("vendor_boot_a"), format!("vendor_boot_v4_a.img")),
            (format!("vbmeta_a"), vbmeta.clone()),
        ];
        test_android_load_verify_fixup(
            0,
            &parts,
            false,
            0,
            &read_test_data(format!("gki_boot_{compression}_kernel_uncompressed")),
            &expected_v3_v4_ramdisk('a'),
            &make_expected_bootconfig(
                &parts,
                &vbmeta,
                false,
                BootStateColor::Green,
                'a',
                TEST_VENDOR_BOOTCONFIG,
                FakeGblOps::GBL_TEST_BOOTCONFIG,
            ),
            EXPECTED_V3_V4_CMDLINE,
            &[],
        )
    }

    #[test]
    fn test_android_load_verify_gzip_boot_v4_vendor_v4_slot_a() {
        test_android_load_verify_boot_v4_compression_slot("gz")
    }

    #[test]
    fn test_android_load_verify_lz4_boot_v4_vendor_v4_slot_a() {
        test_android_load_verify_boot_v4_compression_slot("lz4")
    }

    fn test_android_load_verify_fixup_fails_if_vbmeta_missing_partitions(unlocked: bool) {
        let mut storage = FakeGblOpsStorage::default();
        storage.add_raw_device(c"boot_a", read_test_data("boot_no_ramdisk_v4_a.img"));
        storage.add_raw_device(c"vendor_boot_a", read_test_data("vendor_boot_v4_a.img"));
        storage.add_raw_device(c"init_boot_a", read_test_data("init_boot_a.img"));
        // vbmeta_noop.img has no partition descriptors. Thus nothing should be loaded by avb.
        storage.add_raw_device(c"vbmeta_a", read_test_data("vbmeta_noop.img"));
        let mut ops = FakeGblOps::new(&storage);
        ops.avb_ops.unlock_state = Ok(unlocked);
        ops.avb_ops.rollbacks = HashMap::from([(TEST_ROLLBACK_INDEX_LOCATION, Ok(0))]);
        let mut out_color = None;
        let mut handler = |color,
                           _: Option<&CStr>,
                           _: Option<&[u8]>,
                           _: Option<&[u8]>,
                           _: Option<&[u8]>,
                           _: Option<&[u8]>,
                           _: Option<&[u8]>,
                           _: Option<&[u8]>| {
            out_color = Some(color);
            Ok(())
        };
        ops.avb_handle_verification_result = Some(&mut handler);
        ops.avb_key_validation_status = Some(Ok(KeyValidationStatus::Valid));
        let mut load = AlignedBuffer::new(64 * 1024 * 1024, KERNEL_ALIGNMENT);
        assert!(android_load_verify_fixup(&mut ops, 0, false, (&mut load[..]).into()).is_err());
    }

    #[test]
    fn test_android_load_verify_fixup_fails_if_vbmeta_missing_partitions_unlocked() {
        test_android_load_verify_fixup_fails_if_vbmeta_missing_partitions(true)
    }

    #[test]
    fn test_android_load_verify_fixup_fails_if_vbmeta_missing_partitions_locked() {
        test_android_load_verify_fixup_fails_if_vbmeta_missing_partitions(false)
    }

    #[test]
    fn test_android_load_verify_fixup_with_vendor_kernel_boot() {
        let parts = vec![
            ("boot_a".into(), "boot_no_ramdisk_v4_a.img".into()),
            ("vendor_kernel_boot_a".into(), "vendor_kernel_boot_a.img".into()),
            ("vendor_boot_a".into(), "vendor_boot_v4_a.img".into()),
            ("init_boot_a".into(), "init_boot_a.img".into()),
        ];
        test_android_load_verify_fixup_success(
            'a',
            &parts,
            "vbmeta_v4_v4_init_boot_a.img",
            &read_test_data("kernel_a.img"),
            &[
                read_test_data("vendor_ramdisk_a.img"),
                read_test_data("vendor_kernel_a.img"),
                read_test_data("generic_ramdisk_a.img"),
            ]
            .concat(),
            TEST_VENDOR_BOOTCONFIG,
            EXPECTED_V3_V4_CMDLINE,
            &[("/chosen", c"vendor_kernel", Some(b"1\0"))],
            true,
        );
    }

    #[test]
    fn test_android_load_verify_fixup_with_partition_buffers() {
        let mut storage = FakeGblOpsStorage::default();
        // Zeroes only. Will be provided via preloaded buffer.
        storage.add_raw_device(c"boot_a", vec![0; 1024]);
        // Zeroes only. Will be provided via preloaded buffer.
        storage.add_raw_device(c"vendor_kernel_boot_a", vec![0; 1024]);
        storage.add_raw_device(c"vendor_boot_a", read_test_data("vendor_boot_v4_a.img"));
        storage.add_raw_device(c"init_boot_a", read_test_data("init_boot_a.img"));
        storage.add_raw_device(c"vbmeta_a", read_test_data("vbmeta_v4_v4_init_boot_a.img"));

        let image_buffers: Vec<(Partition, RefCell<Vec<u8>>, bool)> = vec![
            // Preloaded.
            (Partition::Boot, read_test_data("boot_no_ramdisk_v4_a.img").into(), true),
            (Partition::VendorKernelBoot, read_test_data("vendor_kernel_boot_a.img").into(), true),
            // Designated load
            (
                Partition::VendorBoot,
                vec![0u8; read_test_data("vendor_boot_v4_a.img").len()].into(),
                false,
            ),
            (Partition::InitBoot, vec![0u8; read_test_data("init_boot_a.img").len()].into(), false),
        ];
        let vendor_boot_addr = image_buffers[2].1.borrow_mut().as_ptr_range();
        let init_boot_addr = image_buffers[3].1.borrow_mut().as_ptr_range();

        let get_partition_buffer_handler = |img| {
            let (_, buf, pre) = image_buffers.iter().find(|v| v.0 == img).ok_or(Error::NotFound)?;
            match pre {
                true => Ok(PartitionBuffer::Preloaded(into_refmut_bytes(buf.borrow_mut()))),
                _ => Ok(PartitionBuffer::Designated(into_refmut_bytes(buf.borrow_mut()))),
            }
        };

        let mut sync_partition_called = false;
        const TEST_FDT_FIXUP: &str = "fixup-by-sync-partition-buffer";
        const TEST_BOOTCONFIG_FIXUP: &str = "fixup-by-sync-partition-buffer=1\n";
        let mut sync_partition_buffer_handler = |ops: &mut FakeGblOps, sync_preloaded: bool| {
            assert!(!sync_preloaded);
            // Checks that this is called after images are loaded.
            // Designated buffers are loaded with the correct image.
            assert_eq!(*image_buffers[2].1.borrow_mut(), read_test_data("vendor_boot_v4_a.img"));
            assert_eq!(vendor_boot_addr, image_buffers[2].1.borrow_mut().as_ptr_range());
            assert_eq!(*image_buffers[3].1.borrow_mut(), read_test_data("init_boot_a.img"));
            assert_eq!(init_boot_addr, image_buffers[3].1.borrow_mut().as_ptr_range());

            // Override test custom FDT/bootconifg fixup. Checks that this is called before final
            // FDT/bootconfig fixup.
            ops.test_custom_fdt_fixup = Some(TEST_FDT_FIXUP.into());
            ops.test_custom_bootconfig_fixup = Some(TEST_BOOTCONFIG_FIXUP.into());

            sync_partition_called = true;
            Ok(())
        };

        let mut ops = default_test_gbl_ops(&storage);
        ops.get_partition_buffer_handler = Some(&get_partition_buffer_handler);
        ops.sync_partition_buffer_handler = Some(&mut sync_partition_buffer_handler);

        let mut load = AlignedBuffer::new(8 * 1024 * 1024, KERNEL_ALIGNMENT);
        let (ramdisk, fdt, kernel, _) =
            android_load_verify_fixup(&mut ops, 0, false, (&mut load[..]).into()).unwrap();

        let expected_bootconfig = make_expected_bootconfig(
            &vec![
                ("boot_a".into(), "boot_no_ramdisk_v4_a.img".into()),
                ("vendor_kernel_boot_a".into(), "vendor_kernel_boot_a.img".into()),
                ("vendor_boot_a".into(), "vendor_boot_v4_a.img".into()),
                ("init_boot_a".into(), "init_boot_a.img".into()),
            ],
            "vbmeta_v4_v4_init_boot_a.img",
            false,
            BootStateColor::Green,
            'a',
            TEST_VENDOR_BOOTCONFIG,
            TEST_BOOTCONFIG_FIXUP,
        );
        let expected_ramdisk = &[
            read_test_data("vendor_ramdisk_a.img"),
            read_test_data("vendor_kernel_a.img"),
            read_test_data("generic_ramdisk_a.img"),
        ]
        .concat();
        check_ramdisk(ramdisk, expected_ramdisk, &expected_bootconfig);
        assert_eq!(kernel, read_test_data("kernel_a.img"));

        // sync_partition_buffer is called and can affect fixup.
        assert_eq!(
            Fdt::new(fdt).unwrap().get_property("/chosen", FakeGblOps::TEST_CUSTOM_FDT_FIXUP_PROP),
            Ok(TEST_FDT_FIXUP.as_bytes())
        );
        assert!(sync_partition_called);
    }

    /// Helper for checking V2 image loaded from slot A and in normal mode.
    pub(crate) fn checks_loaded_v2_slot_a_normal_mode(ramdisk: &[u8], kernel: &[u8]) {
        let expected_bootconfig = AvbResultBootconfigBuilder::new()
            .vbmeta_size(read_test_data("vbmeta_v2_a.img").len())
            .digest(read_test_data_as_str("vbmeta_v2_a.digest.txt"))
            .partition_digest("boot", read_test_data_as_str("vbmeta_v2_a.boot.digest.txt"))
            .public_key_digest(TEST_PUBLIC_KEY_DIGEST)
            .extra("androidboot.force_normal_boot=1\n")
            .extra(format!("androidboot.slot_suffix=_a\n"))
            .extra("androidboot.gbl.version=0\n")
            .extra(format!("androidboot.gbl.build_number={BUILD_NUMBER}\n"))
            .extra(FakeGblOps::GBL_TEST_BOOTCONFIG)
            .build();
        check_ramdisk(ramdisk, &read_test_data("generic_ramdisk_a.img"), &expected_bootconfig);
        assert_eq!(kernel, read_test_data("kernel_a.img"));
    }

    /// Helper for checking V2 image loaded from slot A and in recovery mode.
    fn checks_loaded_v2_slot_a_recovery_mode(ramdisk: &[u8], kernel: &[u8]) {
        let expected_bootconfig = AvbResultBootconfigBuilder::new()
            .vbmeta_size(read_test_data("vbmeta_v2_a.img").len())
            .digest(read_test_data_as_str("vbmeta_v2_a.digest.txt"))
            .partition_digest("boot", read_test_data_as_str("vbmeta_v2_a.boot.digest.txt"))
            .public_key_digest(TEST_PUBLIC_KEY_DIGEST)
            .extra(format!("androidboot.slot_suffix=_a\n"))
            .extra("androidboot.gbl.version=0\n")
            .extra(format!("androidboot.gbl.build_number={BUILD_NUMBER}\n"))
            .extra(FakeGblOps::GBL_TEST_BOOTCONFIG)
            .build();
        check_ramdisk(ramdisk, &read_test_data("generic_ramdisk_a.img"), &expected_bootconfig);
        assert_eq!(kernel, read_test_data("kernel_a.img"));
    }

    /// Helper for getting default FakeGblOps for tests.
    pub(crate) fn default_test_gbl_ops(storage: &FakeGblOpsStorage) -> FakeGblOps {
        let mut ops = FakeGblOps::new(&storage);
        ops.avb_ops.unlock_state = Ok(false);
        ops.avb_ops.rollbacks = HashMap::from([(TEST_ROLLBACK_INDEX_LOCATION, Ok(0))]);
        ops.avb_key_validation_status = Some(Ok(KeyValidationStatus::Valid));
        ops.current_slot = Some(Ok(slot('a')));
        ops.reboot_mode = Some(Ok(RebootMode::Normal));
        ops
    }

    #[test]
    fn test_android_load_verify_fixup_recovery_mode() {
        // Recovery mode is specified by the absence of bootconfig arg
        // "androidboot.force_normal_boot=1\n" and therefore independent of image versions. We can
        // pick any image version for test. Use v2 for simplicity.
        let mut storage = FakeGblOpsStorage::default();
        storage.add_raw_device(c"boot_a", read_test_data("boot_v2_a.img"));
        storage.add_raw_device(c"vbmeta_a", read_test_data("vbmeta_v2_a.img"));

        let mut ops = default_test_gbl_ops(&storage);
        let mut load = AlignedBuffer::new(8 * 1024 * 1024, KERNEL_ALIGNMENT);
        let (ramdisk, _, kernel, _) =
            android_load_verify_fixup(&mut ops, 0, true, (&mut load[..]).into()).unwrap();
        checks_loaded_v2_slot_a_recovery_mode(ramdisk, kernel)
    }

    #[test]
    fn test_android_main_bcb_normal_mode() {
        let mut storage = FakeGblOpsStorage::default();
        storage.add_raw_device(c"boot_a", read_test_data("boot_v2_a.img"));
        storage.add_raw_device(c"vbmeta_a", read_test_data("vbmeta_v2_a.img"));
        storage.add_raw_device(c"misc", vec![0u8; 4 * 1024 * 1024]);

        let mut ops = default_test_gbl_ops(&storage);
        let mut load_buffer = AlignedBuffer::new(8 * 1024 * 1024, KERNEL_ALIGNMENT);
        let load_buffer = LoadBuffer::Monolithic(&mut load_buffer[..]);
        let (ramdisk, _, kernel, _) = android_main(&mut ops, load_buffer, |_| {}).unwrap();
        checks_loaded_v2_slot_a_normal_mode(ramdisk, kernel)
    }

    #[test]
    fn test_android_main_bcb_recovery_mode() {
        let mut storage = FakeGblOpsStorage::default();
        storage.add_raw_device(c"boot_a", read_test_data("boot_v2_a.img"));
        storage.add_raw_device(c"vbmeta_a", read_test_data("vbmeta_v2_a.img"));
        storage.add_raw_device(c"misc", vec![0u8; 4 * 1024 * 1024]);

        let mut ops = default_test_gbl_ops(&storage);
        ops.write_to_partition_sync("misc", 0, &mut b"boot-recovery".to_vec()).unwrap();
        let mut load_buffer = AlignedBuffer::new(8 * 1024 * 1024, KERNEL_ALIGNMENT);
        let load_buffer = LoadBuffer::Monolithic(&mut load_buffer[..]);
        let (ramdisk, _, kernel, _) = android_main(&mut ops, load_buffer, |_| {}).unwrap();
        checks_loaded_v2_slot_a_recovery_mode(ramdisk, kernel)
    }

    #[test]
    fn test_android_main_reboot_reason_recovery_mode() {
        let mut storage = FakeGblOpsStorage::default();
        storage.add_raw_device(c"boot_a", read_test_data("boot_v2_a.img"));
        storage.add_raw_device(c"vbmeta_a", read_test_data("vbmeta_v2_a.img"));
        storage.add_raw_device(c"misc", vec![0u8; 4 * 1024 * 1024]);

        let mut ops = default_test_gbl_ops(&storage);
        ops.reboot_mode = Some(Ok(RebootMode::Recovery));
        let mut load_buffer = AlignedBuffer::new(8 * 1024 * 1024, KERNEL_ALIGNMENT);
        let load_buffer = LoadBuffer::Monolithic(&mut load_buffer[..]);
        let (ramdisk, _, kernel, _) = android_main(&mut ops, load_buffer, |_| {}).unwrap();
        checks_loaded_v2_slot_a_recovery_mode(ramdisk, kernel)
    }

    /// Helper for checking V2 image loaded from slot B and in normal mode.
    pub(crate) fn checks_loaded_v2_slot_b_normal_mode(ramdisk: &[u8], kernel: &[u8]) {
        let expected_bootconfig = AvbResultBootconfigBuilder::new()
            .vbmeta_size(read_test_data("vbmeta_v2_b.img").len())
            .digest(read_test_data_as_str("vbmeta_v2_b.digest.txt"))
            .partition_digest("boot", read_test_data_as_str("vbmeta_v2_b.boot.digest.txt"))
            .public_key_digest(TEST_PUBLIC_KEY_DIGEST)
            .extra("androidboot.force_normal_boot=1\n")
            .extra(format!("androidboot.slot_suffix=_b\n"))
            .extra("androidboot.gbl.version=0\n")
            .extra(format!("androidboot.gbl.build_number={BUILD_NUMBER}\n"))
            .extra(FakeGblOps::GBL_TEST_BOOTCONFIG)
            .build();
        check_ramdisk(ramdisk, &read_test_data("generic_ramdisk_b.img"), &expected_bootconfig);
        assert_eq!(kernel, read_test_data("kernel_b.img"));
    }

    #[test]
    fn test_android_main_slotted_gbl_slot_a() {
        let mut storage = FakeGblOpsStorage::default();
        storage.add_raw_device(c"boot_a", read_test_data("boot_v2_a.img"));
        storage.add_raw_device(c"vbmeta_a", read_test_data("vbmeta_v2_a.img"));
        storage.add_raw_device(c"misc", vec![0u8; 4 * 1024 * 1024]);

        let mut ops = default_test_gbl_ops(&storage);
        let mut load_buffer = AlignedBuffer::new(8 * 1024 * 1024, KERNEL_ALIGNMENT);
        let load_buffer = LoadBuffer::Monolithic(&mut load_buffer[..]);
        let (ramdisk, _, kernel, _) = android_main(&mut ops, load_buffer, |_| {}).unwrap();
        assert_eq!(ops.mark_boot_attempt_called, 0);
        checks_loaded_v2_slot_a_normal_mode(ramdisk, kernel)
    }

    #[test]
    fn test_android_main_slotless_gbl_slot_a() {
        let mut storage = FakeGblOpsStorage::default();
        storage.add_raw_device(c"boot_a", read_test_data("boot_v2_a.img"));
        storage.add_raw_device(c"vbmeta_a", read_test_data("vbmeta_v2_a.img"));
        storage.add_raw_device(c"misc", vec![0u8; 4 * 1024 * 1024]);

        let mut ops = default_test_gbl_ops(&storage);
        ops.current_slot = Some(Err(Error::Unsupported));
        ops.next_slot = Some(Ok(slot('a')));
        let mut load_buffer = AlignedBuffer::new(8 * 1024 * 1024, KERNEL_ALIGNMENT);
        let load_buffer = LoadBuffer::Monolithic(&mut load_buffer[..]);
        let (ramdisk, _, kernel, _) = android_main(&mut ops, load_buffer, |_| {}).unwrap();
        assert_eq!(ops.mark_boot_attempt_called, 1);
        checks_loaded_v2_slot_a_normal_mode(ramdisk, kernel)
    }

    #[test]
    fn test_android_main_slotted_gbl_slot_b() {
        let mut storage = FakeGblOpsStorage::default();
        storage.add_raw_device(c"boot_b", read_test_data("boot_v2_b.img"));
        storage.add_raw_device(c"vbmeta_b", read_test_data("vbmeta_v2_b.img"));
        storage.add_raw_device(c"misc", vec![0u8; 4 * 1024 * 1024]);

        let mut ops = default_test_gbl_ops(&storage);
        ops.current_slot = Some(Ok(slot('b')));

        let mut load_buffer = AlignedBuffer::new(8 * 1024 * 1024, KERNEL_ALIGNMENT);
        let load_buffer = LoadBuffer::Monolithic(&mut load_buffer[..]);
        let (ramdisk, _, kernel, _) = android_main(&mut ops, load_buffer, |_| {}).unwrap();
        assert_eq!(ops.mark_boot_attempt_called, 0);
        checks_loaded_v2_slot_b_normal_mode(ramdisk, kernel)
    }

    #[test]
    fn test_android_main_slotless_gbl_slot_b() {
        let mut storage = FakeGblOpsStorage::default();
        storage.add_raw_device(c"boot_b", read_test_data("boot_v2_b.img"));
        storage.add_raw_device(c"vbmeta_b", read_test_data("vbmeta_v2_b.img"));
        storage.add_raw_device(c"misc", vec![0u8; 4 * 1024 * 1024]);

        let mut ops = default_test_gbl_ops(&storage);
        ops.current_slot = Some(Err(Error::Unsupported));
        ops.next_slot = Some(Ok(slot('b')));
        let mut load_buffer = AlignedBuffer::new(8 * 1024 * 1024, KERNEL_ALIGNMENT);
        let load_buffer = LoadBuffer::Monolithic(&mut load_buffer[..]);
        let (ramdisk, _, kernel, _) = android_main(&mut ops, load_buffer, |_| {}).unwrap();
        assert_eq!(ops.mark_boot_attempt_called, 1);
        checks_loaded_v2_slot_b_normal_mode(ramdisk, kernel);
    }

    #[test]
    fn test_android_main_unsupported_slot_default_to_a() {
        let mut storage = FakeGblOpsStorage::default();
        storage.add_raw_device(c"boot_a", read_test_data("boot_v2_a.img"));
        storage.add_raw_device(c"vbmeta_a", read_test_data("vbmeta_v2_a.img"));
        storage.add_raw_device(c"misc", vec![0u8; 4 * 1024 * 1024]);

        let mut ops = default_test_gbl_ops(&storage);
        ops.current_slot = Some(Err(Error::Unsupported));
        ops.next_slot = Some(Err(Error::Unsupported));
        let mut load_buffer = AlignedBuffer::new(8 * 1024 * 1024, KERNEL_ALIGNMENT);
        let load_buffer = LoadBuffer::Monolithic(&mut load_buffer[..]);
        let (ramdisk, _, kernel, _) = android_main(&mut ops, load_buffer, |_| {}).unwrap();
        checks_loaded_v2_slot_a_normal_mode(ramdisk, kernel)
    }

    /// Helper for testing that fastboot mode is triggered.
    fn test_fastboot_is_triggered<'a, 'b>(ops: &mut impl GblOps<'a, 'b>) {
        let listener: SharedTestListener = Default::default();
        let mut load_buffer = AlignedBuffer::new(8 * 1024 * 1024, KERNEL_ALIGNMENT);
        let load_buffer = LoadBuffer::Monolithic(&mut load_buffer[..]);
        let (ramdisk, _, kernel, _) = android_main(ops, load_buffer, |fb| {
            listener.add_usb_input(b"getvar:max-fetch-size");
            listener.add_usb_input(b"continue");
            fb.run_n::<2>(
                &mut vec![0u8; 256 * 1024],
                Some(&mut TestLocalSession::default()),
                Some(&listener),
                Some(&listener),
            )
        })
        .unwrap();

        assert_eq!(
            listener.usb_out_queue(),
            make_expected_usb_out(&[b"OKAY0x7fffffff", b"INFOSyncing storage...", b"OKAY",]),
            "\nActual USB output:\n{}",
            listener.dump_usb_out_queue()
        );

        checks_loaded_v2_slot_a_normal_mode(ramdisk, kernel);
    }

    #[test]
    fn test_android_main_bootonce_bootloader_bcb_command_is_cleared() {
        let mut storage = FakeGblOpsStorage::default();
        storage.add_raw_device(c"boot_a", read_test_data("boot_v2_a.img"));
        storage.add_raw_device(c"vbmeta_a", read_test_data("vbmeta_v2_a.img"));
        storage.add_raw_device(c"misc", vec![0u8; 4 * 1024 * 1024]);
        let mut ops = default_test_gbl_ops(&storage);
        ops.write_to_partition_sync("misc", 0, &mut b"bootonce-bootloader".to_vec()).unwrap();
        test_fastboot_is_triggered(&mut ops);

        let mut bcb_buffer = [0u8; BootloaderMessage::SIZE_BYTES];
        ops.read_from_partition_sync("misc", 0, &mut bcb_buffer[..]).unwrap();
        let bcb = BootloaderMessage::from_bytes_ref(&bcb_buffer).unwrap();
        assert_eq!(
            bcb.boot_mode().unwrap(),
            AndroidBootMode::Normal,
            "BCB mode is expected to be cleared after bootonce-bootloader is handled"
        );
    }

    #[test]
    fn test_android_main_enter_fastboot_via_bcb() {
        let mut storage = FakeGblOpsStorage::default();
        storage.add_raw_device(c"boot_a", read_test_data("boot_v2_a.img"));
        storage.add_raw_device(c"vbmeta_a", read_test_data("vbmeta_v2_a.img"));
        storage.add_raw_device(c"misc", vec![0u8; 4 * 1024 * 1024]);
        let mut ops = default_test_gbl_ops(&storage);
        ops.write_to_partition_sync("misc", 0, &mut b"bootonce-bootloader".to_vec()).unwrap();
        test_fastboot_is_triggered(&mut ops);
    }

    #[test]
    fn test_android_main_enter_fastboot_via_reboot_reason() {
        let mut storage = FakeGblOpsStorage::default();
        storage.add_raw_device(c"boot_a", read_test_data("boot_v2_a.img"));
        storage.add_raw_device(c"vbmeta_a", read_test_data("vbmeta_v2_a.img"));
        storage.add_raw_device(c"misc", vec![0u8; 4 * 1024 * 1024]);
        let mut ops = default_test_gbl_ops(&storage);
        ops.reboot_mode = Some(Ok(RebootMode::Bootloader));
        test_fastboot_is_triggered(&mut ops);
    }

    #[test]
    fn test_android_main_enter_fastboot_via_should_stop_in_fastboot() {
        let mut storage = FakeGblOpsStorage::default();
        storage.add_raw_device(c"boot_a", read_test_data("boot_v2_a.img"));
        storage.add_raw_device(c"vbmeta_a", read_test_data("vbmeta_v2_a.img"));
        storage.add_raw_device(c"misc", vec![0u8; 4 * 1024 * 1024]);
        let mut ops = default_test_gbl_ops(&storage);
        ops.stop_in_fastboot = Some(Ok(true));
        test_fastboot_is_triggered(&mut ops);
    }

    #[test]
    fn test_android_main_fastboot_boot() {
        let mut storage = FakeGblOpsStorage::default();
        storage.add_raw_device(c"vbmeta_a", read_test_data("vbmeta_v2_a.img"));
        storage.add_raw_device(c"misc", vec![0u8; 4 * 1024 * 1024]);
        let mut ops = default_test_gbl_ops(&storage);
        ops.stop_in_fastboot = Some(Ok(true));
        ops.current_slot = Some(Ok(slot('a')));

        let listener: SharedTestListener = Default::default();
        let mut load_buffer = AlignedBuffer::new(8 * 1024 * 1024, KERNEL_ALIGNMENT);
        let load_buffer = LoadBuffer::Monolithic(&mut load_buffer[..]);
        let (ramdisk, _, kernel, _) = android_main(&mut ops, load_buffer, |fb| {
            let data = read_test_data(format!("boot_v2_a.img"));
            listener.add_usb_input(format!("download:{:#x}", data.len()).as_bytes());
            listener.add_usb_input(&data);
            listener.add_usb_input(b"boot");
            listener.add_usb_input(b"continue");
            fb.run_n::<2>(
                &mut vec![0u8; 256 * 1024],
                Some(&mut TestLocalSession::default()),
                Some(&listener),
                Some(&listener),
            )
        })
        .unwrap();

        assert_eq!(
            listener.usb_out_queue(),
            make_expected_usb_out(&[
                b"DATA00004000",
                b"OKAY",
                b"INFOBoot image as Android slot a",
                b"OKAY",
            ]),
            "\nActual USB output:\n{}",
            listener.dump_usb_out_queue()
        );

        checks_loaded_v2_slot_a_normal_mode(ramdisk, kernel);
    }

    #[test]
    fn test_android_main_reboot_if_set_active_to_different_slot() {
        let mut storage = FakeGblOpsStorage::default();
        storage.add_raw_device(c"misc", vec![0u8; 4 * 1024 * 1024]);
        let mut ops = default_test_gbl_ops(&storage);
        ops.stop_in_fastboot = Some(Ok(true));
        ops.current_slot = Some(Ok(slot('a')));

        let listener: SharedTestListener = Default::default();
        let mut load_buffer = AlignedBuffer::new(8 * 1024 * 1024, KERNEL_ALIGNMENT);
        let load_buffer = LoadBuffer::Monolithic(&mut load_buffer[..]);
        assert_eq!(
            android_main(&mut ops, load_buffer, |fb| {
                listener.add_usb_input(b"set_active:b");
                listener.add_usb_input(b"continue");
                fb.run_n::<2>(
                    &mut vec![0u8; 256 * 1024],
                    Some(&mut TestLocalSession::default()),
                    Some(&listener),
                    Some(&listener),
                )
            })
            .unwrap_err(),
            Error::UnexpectedReturn.into()
        );

        assert_eq!(
            listener.usb_out_queue(),
            make_expected_usb_out(&[b"OKAY", b"INFOSyncing storage...", b"OKAY",]),
            "\nActual USB output:\n{}",
            listener.dump_usb_out_queue()
        );
    }

    #[test]
    fn test_android_main_enter_fastboot_trigger_sync_preloaded_partition() {
        let mut storage = FakeGblOpsStorage::default();
        storage.add_raw_device(c"boot_a", read_test_data("boot_v2_a.img"));
        storage.add_raw_device(c"vbmeta_a", read_test_data("vbmeta_v2_a.img"));
        storage.add_raw_device(c"misc", vec![0u8; 4 * 1024 * 1024]);

        // Set up designated load buffer for boot_a image
        let img_len = read_test_data("boot_v2_a.img").len();
        let buf = RefCell::new(vec![0u8; img_len]);
        let get_partition_buffer_handler = |img| match img {
            Partition::Boot => Ok(PartitionBuffer::Designated(into_refmut_bytes(buf.borrow_mut()))),
            _ => Err(Error::NotFound),
        };

        // Records the calls and inputs of `GblOps::sync_partitions_buffer()`.
        let mut traces = vec![];
        let mut sync_partition_buffer_handler = |_: &mut FakeGblOps, sync_preloaded: bool| {
            traces.push((sync_preloaded, buf.borrow_mut().clone()));
            Ok(())
        };

        let mut ops = default_test_gbl_ops(&storage);
        ops.get_partition_buffer_handler = Some(&get_partition_buffer_handler);
        ops.sync_partition_buffer_handler = Some(&mut sync_partition_buffer_handler);
        ops.stop_in_fastboot = Some(Ok(true));
        ops.current_slot = Some(Ok(slot('a')));

        let listener: SharedTestListener = Default::default();
        let mut load_buffer = AlignedBuffer::new(8 * 1024 * 1024, KERNEL_ALIGNMENT);
        let load_buffer = LoadBuffer::Monolithic(&mut load_buffer[..]);
        let (ramdisk, _, kernel, _) = android_main(&mut ops, load_buffer, |fb| {
            listener.add_usb_input(b"continue");
            fb.run_n::<2>(
                &mut vec![0u8; 256 * 1024],
                Some(&mut TestLocalSession::default()),
                Some(&listener),
                Some(&listener),
            )
        })
        .unwrap();

        assert_eq!(
            listener.usb_out_queue(),
            make_expected_usb_out(&[b"INFOSyncing storage...", b"OKAY",]),
            "\nActual USB output:\n{}",
            listener.dump_usb_out_queue()
        );

        checks_loaded_v2_slot_a_normal_mode(ramdisk, kernel);

        assert_eq!(
            traces,
            vec![
                // Called with `sync_preloaded=true` due to fastboot, image not loaded yet.
                (true, vec![0u8; img_len]),
                // sync_preloaded = false, image loaded.
                (false, read_test_data("boot_v2_a.img")),
            ]
        );
    }

    #[test]
    fn test_android_main_fastboot_boot_always_sync_preloaded_partition() {
        let mut storage = FakeGblOpsStorage::default();
        storage.add_raw_device(c"vbmeta_a", read_test_data("vbmeta_v2_a.img"));
        storage.add_raw_device(c"misc", vec![0u8; 4 * 1024 * 1024]);

        // Set up designated load buffer for boot_a image
        let img_len = read_test_data("boot_v2_a.img").len();
        let buf = RefCell::new(vec![0u8; img_len]);
        let get_partition_buffer_handler = |img| match img {
            Partition::Boot => Ok(PartitionBuffer::Designated(into_refmut_bytes(buf.borrow_mut()))),
            _ => Err(Error::NotFound),
        };

        // Records the calls and inputs of `GblOps::sync_partitions_buffer()`.
        let mut traces = vec![];
        let mut sync_partition_buffer_handler = |_: &mut FakeGblOps, sync_preloaded: bool| {
            traces.push((sync_preloaded, buf.borrow_mut().clone()));
            Ok(())
        };

        let mut ops = default_test_gbl_ops(&storage);
        ops.get_partition_buffer_handler = Some(&get_partition_buffer_handler);
        ops.sync_partition_buffer_handler = Some(&mut sync_partition_buffer_handler);
        ops.stop_in_fastboot = Some(Ok(true));
        ops.current_slot = Some(Ok(slot('a')));

        let listener: SharedTestListener = Default::default();
        let mut load_buffer = AlignedBuffer::new(8 * 1024 * 1024, KERNEL_ALIGNMENT);
        let load_buffer = LoadBuffer::Monolithic(&mut load_buffer[..]);
        let (ramdisk, _, kernel, _) = android_main(&mut ops, load_buffer, |fb| {
            let data = read_test_data(format!("boot_v2_a.img"));
            listener.add_usb_input(format!("download:{:#x}", data.len()).as_bytes());
            listener.add_usb_input(&data);
            listener.add_usb_input(b"boot");
            listener.add_usb_input(b"continue");
            fb.run_n::<2>(
                &mut vec![0u8; 256 * 1024],
                Some(&mut TestLocalSession::default()),
                Some(&listener),
                Some(&listener),
            )
        })
        .unwrap();

        assert_eq!(
            listener.usb_out_queue(),
            make_expected_usb_out(&[
                b"DATA00004000",
                b"OKAY",
                b"INFOBoot image as Android slot a",
                b"OKAY",
            ]),
            "\nActual USB output:\n{}",
            listener.dump_usb_out_queue()
        );

        checks_loaded_v2_slot_a_normal_mode(ramdisk, kernel);

        assert_eq!(
            traces,
            vec![
                // Called with `sync_preloaded=true` due to fastboot, images not loaded yet.
                (true, vec![0u8; img_len]),
                // Called with `sync_preloaded=false`, after images are loaded.
                (false, read_test_data("boot_v2_a.img")),
            ]
        );
    }
}
