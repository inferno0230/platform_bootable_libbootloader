// Copyright 2025, The Android Open Source Project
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

//! Android virtualization framework support for GBL

use super::load::BootImageV3Info;
use crate::constants::{ImageType, PAGE_SIZE};
use crate::image_buffer::ImageBuffer;
use crate::{gbl_println, GblOps, KiB, Result};
use avb::SlotVerifyData;
use avb_bindgen::{avb_vbmeta_image_header_to_host_byte_order, AvbVBMetaImageHeader};
use bootparams::bootconfig::BootConfigBuilder;
use core::ffi::CStr;
use core::fmt::Write;
use core::mem::{align_of, size_of, MaybeUninit};
use crypto::Sha512Ctx;
use fdt::{fdt_encode_cell_sized_property, std_props, Fdt};
use liberror::Error;
use opendice::{
    bcc_format_config_descriptor,
    dice::{Config, DiceMode, InputValues, HASH_SIZE, HIDDEN_SIZE},
    dice_android_handover_main_flow, DiceConfigValues,
};
use safemath::SafeNum;
use static_assertions::const_assert;
use zerocopy::{Immutable, IntoBytes};

pub const DEFAULT_PVMFW_PART_NAME_CSTR: &CStr = c"pvmfw";
const NUM_PVMFW_CONFIG_ENTRIES: usize = 4;

type EntryBufsArray<'a> = [&'a [u8]; NUM_PVMFW_CONFIG_ENTRIES];

fn align_up(size: usize, alignment: usize) -> Result<usize> {
    Ok(SafeNum::from(size).round_up(alignment).try_into().map_err(Error::ArithmeticOverflow)?)
}

const fn align_up_const(size: usize, alignment: usize) -> usize {
    let offset = alignment.checked_sub(1).unwrap();
    size.checked_add(offset).unwrap() & !offset
}

/// Places pvmfw firmware binary into reserved memory region
///
/// Assembles the pvmfw binary and its configuration data into a single blob, and places it into a
/// reserved memory region for later use by the hypervisor.
///
/// As per the requirements outlined at
/// https://cs.android.com/android/platform/superproject/main/+/main:packages/modules/Virtualization/guest/pvmfw/README.md,
/// pvmfw expects to have been loaded at 4KiB-aligned address. Therefore we respect this alignment
/// when loading the binary image. The bootloader is expected to describe the region using a
/// reserved memory device tree node, with both address and size properly aligned to the page size
/// used by the hypervisor. The configuration data must be 4KiB-aligned as well, while each config
/// entry must be 8b-aligned.
///
/// See more details of pvmfw loading, the configuration data layout, and meaning of
/// individual config entries at the link above.
///
/// # Arguments
///
/// * `ops` - an implementation of `GblOps`
/// * `pvmfw_partition_buf` - a byte slice containing a preloaded pvmfw partition
/// * `entries` - an array of individual pvmfw configuration entries (as byte slices) - appended to
/// the configuration header unchanged
///
/// # Returns
///
/// * `Ok(ImageBuffer)` - on success, the newly allocated image buffer containing the final pvmfw
/// data structure (the binary and appended configuration data)
/// * `Err(InvalidArgument)` - if the pvmfw partition cannot be parsed
/// * `Err(BadBufferSize)` - if pvmfw binary cannot be extracted or the size data is invalid
/// * `Err(BufferTooSmall)` - of the pvmfw binary and config data doesn't fit into the target buffer
/// * `Err(ArithmeticOverflow)` - on overflow when calculating image buffer size
pub fn pvmfw_place_in_memory<'a, 'b>(
    ops: &mut impl GblOps<'a, 'b>,
    pvmfw_partition_buf: &[u8],
    entries: EntryBufsArray,
) -> Result<ImageBuffer<'b>> {
    // Parse the partition header and extract the pvmfw binary
    let info = BootImageV3Info::new(pvmfw_partition_buf)?;
    let pvmfw_bin =
        pvmfw_partition_buf.get(info.kernel_range.clone()).ok_or(Error::BadBufferSize)?;
    let pvmfw_bin_size = pvmfw_bin.len();
    assert!(pvmfw_bin_size % PvmfwConfHeader::ALIGNMENT == 0, "expected 4k aligned buffer");

    // Request buffer
    let image_size = calc_pvmfw_data_image_size(pvmfw_bin_size, &entries)?;
    let mut target_buf = ops.get_image_buffer(ImageType::PvmfwData, image_size.try_into()?)?;

    // SAFETY: the used buffer will be fully initialized by writing pvmfw binary and padding
    unsafe { target_buf.advance_used(pvmfw_bin_size) }?;
    target_buf.used_mut().copy_from_slice(pvmfw_bin);

    // Append the rest of the configuration
    write_pvmfw_config(&mut target_buf, entries)?;
    Ok(target_buf)
}

/// Add a device tree node describing pvmfw memory carveout. This is default behavior, required for
/// pKVM, and can be overridden for other hypervisors by removing the
/// `/reserved-memory/pkvm_guest_firmware` node in `ops.fixup_device_tree`.
pub fn pkvm_describe_pvmfw_resvmem<'a, T>(fdt: &mut Fdt<T>, buffer: &ImageBuffer<'a>) -> Result<()>
where
    T: AsMut<[u8]> + AsRef<[u8]>,
{
    const RESVMEM_PATH: &str = "/reserved-memory";
    const PVMFW_RESVMEM_PATH: &str = "/reserved-memory/pkvm_guest_firmware";
    const MAX_REG_CELLS: usize = 8;
    const FDT_CELL_SIZE: usize = 4;

    let mut reg_buf = [0u8; MAX_REG_CELLS * FDT_CELL_SIZE];

    // Determine the number of u32 cells for 'reg' address and size, use default values if missing
    let addr_cells = fdt.get_property_u32(RESVMEM_PATH, std_props::ADDRESS_CELLS).unwrap_or(2u32);
    let size_cells = fdt.get_property_u32(RESVMEM_PATH, std_props::SIZE_CELLS).unwrap_or(1u32);

    // Serialize region address and size, and write DT node properties
    let reg_bytes = fdt_encode_cell_sized_property(
        &[(buffer.as_ref().as_ptr() as usize), buffer.capacity()],
        &[addr_cells, size_cells],
        &mut reg_buf,
    )?;

    fdt.set_property(
        PVMFW_RESVMEM_PATH,
        std_props::COMPATIBLE,
        b"linux,pkvm-guest-firmware-memory\0",
    )?;
    fdt.set_property(PVMFW_RESVMEM_PATH, std_props::REG, &reg_buf[..reg_bytes])?;
    fdt.set_property(PVMFW_RESVMEM_PATH, std_props::NO_MAP, &[])?;
    Ok(())
}

/// Pvmfw configuration entry implementation; see:
/// https://cs.android.com/android/platform/superproject/main/+/main:packages/modules/Virtualization/guest/pvmfw/README.md
#[repr(C, packed)]
#[derive(Copy, Clone, Default, PartialEq, Eq, Immutable, IntoBytes)]
struct PvmfwConfEntry {
    offset: u32,
    size: u32,
}

const_assert!(PvmfwConfEntry::ALIGNMENT >= align_of::<PvmfwConfEntry>());

impl PvmfwConfEntry {
    const ALIGNMENT: usize = 8;
}

/// Pvmfw configuration header implementation; see:
/// https://cs.android.com/android/platform/superproject/main/+/main:packages/modules/Virtualization/guest/pvmfw/README.md
#[repr(C, packed)]
#[derive(Copy, Clone, Default, PartialEq, Eq, Immutable, IntoBytes)]
struct PvmfwConfHeader {
    magic: u32,
    version: u32,
    total_size: u32,
    flags: u32,
    entries: [PvmfwConfEntry; NUM_PVMFW_CONFIG_ENTRIES],
}

const_assert!(PvmfwConfHeader::ALIGNMENT >= align_of::<PvmfwConfHeader>());

impl PvmfwConfHeader {
    const MAGIC: u32 = u32::from_ne_bytes(*b"pvmf");
    const DEFAULT_FLAGS: u32 = 0; // Flags field is currently unused and must be zero
    const ALIGNMENT: usize = KiB!(4);
    const PADDED_SIZE: usize = align_up_const(size_of::<Self>(), PvmfwConfEntry::ALIGNMENT);

    fn make_config_entries(
        entry_bufs: EntryBufsArray,
    ) -> Result<([PvmfwConfEntry; NUM_PVMFW_CONFIG_ENTRIES], u32)> {
        let mut total_size = SafeNum::from(Self::PADDED_SIZE);
        let mut entries = [PvmfwConfEntry::default(); NUM_PVMFW_CONFIG_ENTRIES];
        for (i, e) in entry_bufs.iter().enumerate() {
            entries[i].offset = total_size.try_into().map_err(Error::ArithmeticOverflow)?;
            entries[i].size = e.len().try_into()?;
            total_size += align_up(e.len(), PvmfwConfEntry::ALIGNMENT)?;
        }
        Ok((entries, total_size.try_into().map_err(Error::ArithmeticOverflow)?))
    }

    const fn encode_pvmfw_config_version(major: u16, minor: u16) -> u32 {
        ((major as u32) << 16) | (minor as u32)
    }

    fn new(entries: EntryBufsArray) -> Result<Self> {
        let (entries, total_size) = Self::make_config_entries(entries)?;
        Ok(Self {
            magic: Self::MAGIC,
            version: Self::encode_pvmfw_config_version(1, 2),
            flags: Self::DEFAULT_FLAGS,
            total_size,
            entries,
        })
    }
}

/// Returns total size of pvmfw configuration data for given entries
fn calc_pvmfw_data_image_size(pvmfw_bin_size: usize, entries: &EntryBufsArray) -> Result<usize> {
    let mut total = SafeNum::from(pvmfw_bin_size) + PvmfwConfHeader::PADDED_SIZE;
    for e in entries {
        total += align_up(e.len(), PvmfwConfEntry::ALIGNMENT)?;
    }
    // Size must be aligned to the page size used by the hypervisor
    Ok(align_up(total.try_into().map_err(Error::ArithmeticOverflow)?, PAGE_SIZE)?)
}

/// Write the pvmfw configuration to the image buffer. Creates the configuration header and appends
/// the configuration entries.
fn write_pvmfw_config(imgbuf: &mut ImageBuffer, entries: EntryBufsArray) -> Result<()> {
    let uninit = imgbuf
        .tail()
        .get_mut(..PvmfwConfHeader::PADDED_SIZE)
        .ok_or(Error::BufferTooSmall(Some(PvmfwConfHeader::PADDED_SIZE)))?;
    if uninit.as_ptr().align_offset(PvmfwConfHeader::ALIGNMENT.into()) != 0 {
        return Err(Error::InvalidAlignment.into());
    }

    // Initialize bytes by writing pvmfw config header bytes to uninit part
    let header = PvmfwConfHeader::new(entries)?;
    let (_, pad) = MaybeUninit::fill_from(uninit, header.as_bytes().iter().copied());
    MaybeUninit::fill(pad, 0u8);
    // SAFETY: successfully initialized buffer by creating config header + padding
    unsafe { imgbuf.advance_used(PvmfwConfHeader::PADDED_SIZE) }?;

    // Append the entries after the header and add padding
    for entry in entries {
        let entry_size = entry.len();
        let padded_size = align_up(entry_size, PvmfwConfEntry::ALIGNMENT)?;
        let uninit =
            imgbuf.tail().get_mut(..padded_size).ok_or(Error::BufferTooSmall(Some(padded_size)))?;
        let (_, pad) = MaybeUninit::fill_from(uninit, entry.into_iter().copied());
        MaybeUninit::fill(pad, 0u8);
        // SAFETY: successfully initialized buffer by copying the entry contents + padding
        unsafe { imgbuf.advance_used(padded_size) }?;
    }
    Ok(())
}

fn get_vendor_hashtree_digest<'a>(verify_data: &'a SlotVerifyData<'a>) -> Option<&'a [u8]> {
    const HASHTREE_DIGEST_PROPNAME: &str = "com.android.build.microdroid-vendor.root_digest";

    for data in verify_data.vbmeta_data() {
        let part_name = data.partition_name().to_str().unwrap_or_default();
        if part_name == "vbmeta" || part_name == "vbmeta_vendor" {
            if let Some(digest) = data.get_property_value(HASHTREE_DIGEST_PROPNAME) {
                return Some(digest);
            }
        }
    }
    None
}

// Enough space for a device tree containing hashtree digest and secretkeeper public key.
const REF_DT_AVF_PATH: &str = "/avf";
const HOST_DT_AVF_PATH: &str = "/avf/reference/avf";
const SK_PUB_KEY_PROP: &CStr = c"secretkeeper_public_key";
const VENDOR_HASH_PROP: &CStr = c"vendor_hashtree_descriptor_root_digest";

/// Return an FDT - the VM reference DT, and copy the properties to host DT.
pub fn pvmfw_build_reference_dt<'a, 'b, 'c, T>(
    ops: &mut impl GblOps<'a, 'b>,
    verify_data: &SlotVerifyData,
    host_dt: &mut Fdt<T>,
    output_buffer: &'c mut [u8],
) -> Result<&'c [u8]>
where
    T: AsMut<[u8]> + AsRef<[u8]>,
{
    // Create a new empty device tree making sure buffer is 8-byte aligned (libfdt requirement).
    let offset = output_buffer.as_ptr().align_offset(8);
    let mut ref_dt = Fdt::new_empty(&mut output_buffer[offset..])?;

    // Reference DT nodes must be present
    ref_dt.ensure_node(REF_DT_AVF_PATH)?;
    host_dt.ensure_node(HOST_DT_AVF_PATH)?;

    // Write the secretkeeper public key
    {
        // The maximum size of a key returned from a Secretkeeper implementation depends on the
        // type of the key, so reserve enough for the largest key. See details:
        // https://cs.android.com/android/platform/superproject/main/+/main:external/trusty/bootloader/ql-tipc/include/trusty/secretkeeper.h;l=44
        const SECRETKEEPER_KEY_BUFFER_SIZE: usize = 128;

        let mut sk_buf = [0u8; SECRETKEEPER_KEY_BUFFER_SIZE];
        let secretkeeper_public_key =
            ops.avf_read_secretkeeper_public_key(&mut sk_buf).ok().flatten();
        if let Some(sk_key) = secretkeeper_public_key {
            ref_dt.set_property(REF_DT_AVF_PATH, SK_PUB_KEY_PROP, sk_key)?;
            host_dt.set_property(HOST_DT_AVF_PATH, SK_PUB_KEY_PROP, sk_key)?;
        }
    }

    // Write the vendor hashtree digest value
    let hashtree_digest = get_vendor_hashtree_digest(verify_data);
    if let Some(digest) = hashtree_digest {
        ref_dt.set_property(REF_DT_AVF_PATH, VENDOR_HASH_PROP, digest)?;
        host_dt.set_property(HOST_DT_AVF_PATH, VENDOR_HASH_PROP, digest)?;
    }

    ref_dt.shrink_to_fit()?;
    let ref_dt_size = ref_dt.header_ref()?.actual_size();
    Ok(&output_buffer[..ref_dt_size])
}

/// Add AVF-specific parameters to bootconfig
///
/// # Note
/// `androidboot.hypervisor.version` is free-form and should be set by vendor via bootconfig fixup
pub fn avf_update_bootconfig<'a, 'b>(
    ops: &mut impl GblOps<'a, 'b>,
    bootconfig: &mut BootConfigBuilder,
) -> core::result::Result<(), Error> {
    const PROTECTED_PROP: &str = "androidboot.hypervisor.protected_vm.supported";
    const UNPROTECTED_PROP: &str = "androidboot.hypervisor.vm.supported";

    for prop in [PROTECTED_PROP, UNPROTECTED_PROP] {
        if bootconfig.config_str().contains(prop) {
            gbl_println!(
                ops,
                "WARNING: Unexpected property `{prop}` is detected in the platform \
                bootconfig, this will not be supported by GBL in the future versions and will \
                cause GBL boot failure."
            );
        } else {
            write!(bootconfig, "{prop}=true\n")?;
        }
    }
    write!(bootconfig, "androidboot.hypervisor.version=GBLAVF\n")?;
    Ok(())
}

fn parse_vbmeta_header(data: &[u8]) -> Result<(AvbVBMetaImageHeader, &[u8])> {
    const AVB_VBMETA_HEADER_SIZE: usize = size_of::<AvbVBMetaImageHeader>();
    const AVB_VBMETA_HEADER_MAGIC: &[u8; 4] = b"AVB0";

    if data.len() < AVB_VBMETA_HEADER_SIZE || !data.starts_with(AVB_VBMETA_HEADER_MAGIC) {
        return Err(Error::InvalidInput.into());
    }
    let (header_raw, rest) = data.split_at(AVB_VBMETA_HEADER_SIZE);
    let mut header = AvbVBMetaImageHeader::default();
    // SAFETY: `header_raw` is at least `AVB_VBMETA_HEADER_SIZE` bytes long, so it is valid for
    // reads of that size. It is aligned and corresponds to a valid serialized
    // `AvbVBMetaImageHeader`. `header` is a properly initialized `AvbVBMetaImageHeader` and its
    // mutable reference is valid. The C function is not expected to read or write outside of
    // `AVB_VBMETA_HEADER_SIZE`.
    unsafe {
        avb_vbmeta_image_header_to_host_byte_order(
            header_raw.as_ptr() as *const AvbVBMetaImageHeader,
            &mut header,
        )
    };
    Ok((header, rest))
}

fn get_authority_hash(verify_data: &SlotVerifyData) -> Result<[u8; HASH_SIZE]> {
    let mut ctx = Sha512Ctx::new();
    for data in verify_data.vbmeta_data() {
        let part_name = data.partition_name().to_str().unwrap_or_default();
        if part_name != "vbmeta" && part_name != "vbmeta_system" {
            continue;
        }
        let (header, rest) = parse_vbmeta_header(data.data())?;
        let pk_start =
            SafeNum::from(header.authentication_data_block_size) + header.public_key_offset;
        let pk_end: usize =
            (pk_start + header.public_key_size).try_into().map_err(Error::ArithmeticOverflow)?;
        let pk_start: usize = pk_start.try_into().map_err(Error::ArithmeticOverflow)?;
        ctx.update(&rest.get(pk_start..pk_end).ok_or(Error::OutOfRange)?);
    }
    Ok(ctx.finish())
}

/// Prepare the DICE handover config entry of pvmfw
pub fn pvmfw_build_dice_handover<'a, 'b, 'c>(
    ops: &mut impl GblOps<'a, 'b>,
    verify_data: &SlotVerifyData,
    output_buffer: &'c mut [u8],
) -> Result<&'c [u8]> {
    const MAX_CONFIG_SIZE: usize = 64; // Enough for our config descriptor
    const VENDOR_HANDOVER_SIZE: usize = KiB!(1); // Enough for vendor DICE handover

    // Get vendor handover
    let mut vendor_handover_buffer = [0u8; VENDOR_HANDOVER_SIZE];
    let vendor_handover = ops.avf_read_vendor_dice_handover(&mut vendor_handover_buffer)?;

    // Determine dice mode
    let mode = if ops.avb_read_is_device_unlocked()? {
        DiceMode::kDiceModeMaintenance
    } else {
        DiceMode::kDiceModeNormal
    };

    let code: [u8; HASH_SIZE] = verify_data.calculate_sha512_digest();
    let authority = get_authority_hash(verify_data)?;
    let hidden = [0u8; HIDDEN_SIZE]; // Leave hidden input empty.

    // Create config
    let config_values = DiceConfigValues {
        component_name: Some(c"pvmfw"),
        resettable: true,
        rkp_vm_marker: true,
        ..Default::default()
    };

    let mut conf_desc_buffer = [0u8; MAX_CONFIG_SIZE];
    let conf_size = bcc_format_config_descriptor(&config_values, &mut conf_desc_buffer)
        .map_err(Error::DiceError)?;
    let config_desc = Config::Descriptor(&conf_desc_buffer[..conf_size]);

    // Get next handover
    let input_values = InputValues::new(code, config_desc, authority, mode, hidden);
    let next_handover_size =
        dice_android_handover_main_flow(&vendor_handover, &input_values, output_buffer)
            .map_err(Error::DiceError)?;

    Ok(&output_buffer[..next_handover_size])
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::ops::test::{FakeGblOps, FakeGblOpsStorage};
    use core::mem::MaybeUninit;
    use libtestutils::AlignedBuffer;
    use std::collections::LinkedList;

    fn dummy_pvmfw_partition(fill_value: u8) -> Vec<u8> {
        const HEADER_SIZE: usize = 4096;
        const PARTITION_SIZE: usize = 8192;

        let mut partition = vec![
            0x41, 0x4e, 0x44, 0x52, // magic
            0x4f, 0x49, 0x44, 0x21, // magic
            0x00, 0x0c, 0x00, 0x00, // kernel size (binary size)
            0x00, 0x00, 0x00, 0x00, // ramdisk size
            0x8b, 0x01, 0x00, 0x1e, // os version
            0x2c, 0x06, 0x00, 0x00, // header size
            0x00, 0x00, 0x00, 0x00, // reserved
            0x00, 0x00, 0x00, 0x00, // reserved
            0x00, 0x00, 0x00, 0x00, // reserved
            0x00, 0x00, 0x00, 0x00, // reserved
            0x03, 0x00, 0x00, 0x00, // version
        ];
        partition.resize(PARTITION_SIZE, 0);
        partition[HEADER_SIZE..HEADER_SIZE + 0xc00].fill(fill_value);
        partition
    }

    fn add_image_buffer<'a, 'b: 'a>(
        ops: &mut FakeGblOps<'_, 'a>,
        buf: &'b mut AlignedBuffer<MaybeUninit<u8>>,
    ) {
        let buf_image = ImageBuffer::new(ImageType::PvmfwData, buf.as_mut()).unwrap();
        let mut list = LinkedList::<ImageBuffer>::new();
        list.push_back(buf_image);
        ops.image_buffers.insert(ImageType::PvmfwData, list);
    }

    #[test]
    fn test_pvmfw_place_in_memory() {
        let mut pvmfw_buf_aligned =
            AlignedBuffer::new_uninit(0x100000, ImageType::PvmfwData.alignment());
        let storage = FakeGblOpsStorage::default();
        let mut ops = FakeGblOps::new(&storage);
        add_image_buffer(&mut ops, &mut pvmfw_buf_aligned);

        const FILL_VALUE: u8 = 0xAB;
        let mut pvmfw_partition = dummy_pvmfw_partition(FILL_VALUE);
        let reg =
            pvmfw_place_in_memory(&mut ops, &mut pvmfw_partition, [&[]; NUM_PVMFW_CONFIG_ENTRIES])
                .unwrap();
        let used_bytes = reg.used();

        assert_eq!(used_bytes.len(), PAGE_SIZE + PvmfwConfHeader::PADDED_SIZE);
        assert!(&used_bytes[..0xc00].iter().all(|&b| b == FILL_VALUE));
    }

    #[test]
    fn test_pvmfw_place_in_memory_bad_header() {
        let mut pvmfw_buf_aligned =
            AlignedBuffer::new_uninit(0x100000, ImageType::PvmfwData.alignment());
        let storage = FakeGblOpsStorage::default();
        let mut ops = FakeGblOps::new(&storage);
        add_image_buffer(&mut ops, &mut pvmfw_buf_aligned);

        let mut pvmfw_partition = [0u8; 0x1000];
        assert!(pvmfw_place_in_memory(
            &mut ops,
            &mut pvmfw_partition,
            [&[]; NUM_PVMFW_CONFIG_ENTRIES]
        )
        .is_err());
    }

    #[test]
    fn test_pkvm_describe_pvmfw_resvmem() {
        let mut buf = AlignedBuffer::new_uninit(10, ImageType::PvmfwData.alignment());
        let imbuf = ImageBuffer::new(ImageType::PvmfwData, buf.as_mut()).unwrap();

        let init = include_bytes!("../../../libfdt/test/data/res_mem_min_dt.dtb").to_vec();
        let mut fdt_buf = vec![0u8; init.len() + 512];
        let mut fdt = Fdt::new_from_init(&mut fdt_buf[..], &init[..]).unwrap();

        assert_eq!(
            fdt.get_property("/reserved-memory", std_props::ADDRESS_CELLS).unwrap(),
            &[0x0, 0x0, 0x0, 0x2]
        );
        assert_eq!(
            fdt.get_property("/reserved-memory", std_props::SIZE_CELLS).unwrap(),
            &[0x0, 0x0, 0x0, 0x2]
        );
        assert!(fdt.get_property("/reserved-memory/pkvm_guest_firmware", std_props::REG).is_err());

        assert!(pkvm_describe_pvmfw_resvmem(&mut fdt, &imbuf).is_ok());
        assert_eq!(
            fdt.get_property("/reserved-memory/pkvm_guest_firmware", std_props::COMPATIBLE)
                .unwrap(),
            b"linux,pkvm-guest-firmware-memory\0",
        );
        assert_eq!(
            fdt.get_property("/reserved-memory/pkvm_guest_firmware", std_props::NO_MAP).unwrap(),
            &[]
        );
        let reg_prop =
            fdt.get_property("/reserved-memory/pkvm_guest_firmware", std_props::REG).unwrap();
        assert_eq!(&reg_prop[..8], (imbuf.as_ref().as_ptr() as usize).to_be_bytes());
        assert_eq!(&reg_prop[8..], imbuf.capacity().to_be_bytes());
    }

    #[test]
    fn test_write_pvmfw_config() {
        let mut buf = AlignedBuffer::new_uninit(1000, ImageType::PvmfwData.alignment());
        let mut imbuf = ImageBuffer::new(ImageType::PvmfwData, buf.as_mut()).unwrap();

        const DATA_LEN: usize = 10;
        let data_len_padded = align_up(DATA_LEN, 8).unwrap();

        let data = [[1u8; DATA_LEN], [2u8; DATA_LEN], [3u8; DATA_LEN], [4u8; DATA_LEN]];
        write_pvmfw_config(&mut imbuf, [&data[0], &data[1], &data[2], &data[3]]).unwrap();

        let config = imbuf.used();
        let header: &PvmfwConfHeader = unsafe { &*(config.as_ptr() as *const PvmfwConfHeader) };

        let expected_entries = [
            PvmfwConfEntry { offset: PvmfwConfHeader::PADDED_SIZE as u32, size: DATA_LEN as u32 },
            PvmfwConfEntry {
                offset: (PvmfwConfHeader::PADDED_SIZE + data_len_padded) as u32,
                size: DATA_LEN as u32,
            },
            PvmfwConfEntry {
                offset: (PvmfwConfHeader::PADDED_SIZE + data_len_padded * 2) as u32,
                size: DATA_LEN as u32,
            },
            PvmfwConfEntry {
                offset: (PvmfwConfHeader::PADDED_SIZE + data_len_padded * 3) as u32,
                size: DATA_LEN as u32,
            },
        ];
        let expected_header = PvmfwConfHeader {
            magic: PvmfwConfHeader::MAGIC,
            version: PvmfwConfHeader::encode_pvmfw_config_version(1, 2),
            total_size: config.len() as u32,
            flags: PvmfwConfHeader::DEFAULT_FLAGS,
            entries: expected_entries,
        };

        assert!(header == &expected_header);
        for i in 0..NUM_PVMFW_CONFIG_ENTRIES {
            let offset = expected_entries[i].offset as usize;
            let size = expected_entries[i].size as usize;
            assert_eq!(&config[offset..offset + size], data[i]);
            assert!(&config[offset + size..offset + data_len_padded].iter().all(|&v| v == 0u8));
        }
    }

    #[test]
    fn test_write_empty_pvmfw_config() {
        let mut buf = AlignedBuffer::new_uninit(1000, ImageType::PvmfwData.alignment());
        let mut imbuf = ImageBuffer::new(ImageType::PvmfwData, buf.as_mut()).unwrap();

        write_pvmfw_config(&mut imbuf, [&[]; NUM_PVMFW_CONFIG_ENTRIES]).unwrap();

        let config = imbuf.used();
        let header: &PvmfwConfHeader = unsafe { &*(config.as_ptr() as *const PvmfwConfHeader) };
        let expected_header = PvmfwConfHeader {
            magic: PvmfwConfHeader::MAGIC,
            version: PvmfwConfHeader::encode_pvmfw_config_version(1, 2),
            total_size: config.len() as u32,
            flags: PvmfwConfHeader::DEFAULT_FLAGS,
            entries: [
                PvmfwConfEntry { offset: PvmfwConfHeader::PADDED_SIZE as u32, size: 0 },
                PvmfwConfEntry { offset: PvmfwConfHeader::PADDED_SIZE as u32, size: 0 },
                PvmfwConfEntry { offset: PvmfwConfHeader::PADDED_SIZE as u32, size: 0 },
                PvmfwConfEntry { offset: PvmfwConfHeader::PADDED_SIZE as u32, size: 0 },
            ],
        };
        assert!(header == &expected_header);
        assert_eq!(config.len(), PvmfwConfHeader::PADDED_SIZE);
    }

    #[test]
    fn test_write_avf_bootconfig() {
        let protected = "androidboot.hypervisor.protected_vm.supported";
        let unprotected = "androidboot.hypervisor.vm.supported";
        let mut ops = FakeGblOps::new(&[][..]);
        let mut bootconf_buffer = [0u8; 128];
        let mut bootconfig = BootConfigBuilder::new(&mut bootconf_buffer).unwrap();

        let bootconf_str = bootconfig.config_str();
        assert!(!bootconf_str.contains(protected));
        assert!(!bootconf_str.contains(unprotected));

        avf_update_bootconfig(&mut ops, &mut bootconfig).unwrap();
        assert_eq!(bootconfig.config_str().matches(protected).count(), 1);
        assert_eq!(bootconfig.config_str().matches(unprotected).count(), 1);

        avf_update_bootconfig(&mut ops, &mut bootconfig).unwrap();
        assert_eq!(bootconfig.config_str().matches(protected).count(), 1);
        assert_eq!(bootconfig.config_str().matches(unprotected).count(), 1);
    }
}
