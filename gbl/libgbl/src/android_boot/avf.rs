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
use crate::android_boot::load::split;
use crate::{gbl_println, GblOps, KiB, Result};
use avb::SlotVerifyData;
use bootparams::bootconfig::BootConfigBuilder;
use core::ffi::CStr;
use core::fmt::Write;
use core::mem::{align_of, size_of};
use fdt::{fdt_encode_cell_sized_property, std_props, Fdt};
use liberror::Error;
use safemath::SafeNum;
use static_assertions::const_assert;
use zerocopy::{Immutable, IntoBytes};

pub const DEFAULT_PVMFW_PART_NAME_CSTR: &CStr = c"pvmfw";
const NUM_PVMFW_CONFIG_ENTRIES: usize = 4;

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
/// * `output_buffer` - the location the final pvmfw binary and config data will be written to
/// * `ops` - an implementation of `GblOps`
/// * `pvmfw_partition_buf` - a byte slice containing a preloaded pvmfw partition
/// * `vendor_digest` - a `HashtreeDigest` implementation (eg `SlotVerifyData`) used to extract
/// the vendor hashtree digest
/// * `host_fdt` - the host device tree
///
/// # Returns
///
/// * `Ok(usize)` - on success; the final binary + configuration data is written to memory, and
/// total size is returned
/// * `Err(InvalidArgument)` - if the pvmfw partition cannot be parsed
/// * `Err(BadBufferSize)` - if pvmfw binary cannot be extracted or the size data is invalid
/// * `Err(BufferTooSmall)` - of the pvmfw binary and config data doesn't fit into the target buffer
/// * `Err(ArithmeticOverflow)` - on overflow when calculating image buffer size
pub fn pvmfw_place_in_memory<'a, 'b, T>(
    output_buffer: &mut [u8],
    ops: &mut impl GblOps<'a, 'b>,
    pvmfw_partition_buf: &[u8],
    vendor_digest: &impl HashtreeDigest,
    host_fdt: &mut Fdt<T>,
) -> Result<usize>
where
    T: AsRef<[u8]> + AsMut<[u8]>,
{
    // Parse the partition header and extract the pvmfw binary
    let info = BootImageV3Info::new(pvmfw_partition_buf)?;
    let pvmfw_bin =
        pvmfw_partition_buf.get(info.kernel_range.clone()).ok_or(Error::BadBufferSize)?;
    let pvmfw_bin_size = pvmfw_bin.len();
    assert!(
        pvmfw_bin_size % PvmfwConfHeader::ALIGNMENT == 0,
        "expected {} aligned buffer",
        PvmfwConfHeader::ALIGNMENT
    );
    let (binary, config) = output_buffer
        .split_at_mut_checked(pvmfw_bin_size)
        .ok_or(Error::BufferTooSmall(Some(pvmfw_bin_size)))?;
    binary.copy_from_slice(pvmfw_bin);

    // Append the pvmfw configuration data and update host dt
    let config_size = write_pvmfw_config(config, ops, vendor_digest, host_fdt)?;
    let total_size = config_size + pvmfw_bin_size;
    pkvm_describe_pvmfw_resvmem(host_fdt, &output_buffer[..total_size])?;

    gbl_println!(ops, "AVF: init success");
    Ok(total_size)
}

/// Add a device tree node describing pvmfw memory carveout. This is default behavior, required for
/// pKVM, and can be overridden for other hypervisors by removing the
/// `/reserved-memory/pkvm_guest_firmware` node in `ops.fixup_device_tree`.
fn pkvm_describe_pvmfw_resvmem<'a, T>(fdt: &mut Fdt<T>, buffer: &[u8]) -> Result<()>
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
        &[(buffer.as_ptr() as usize), buffer.len()],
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
        entry_sizes: &[(usize, usize)],
    ) -> Result<([PvmfwConfEntry; NUM_PVMFW_CONFIG_ENTRIES], u32)> {
        let mut total_size = SafeNum::from(Self::PADDED_SIZE);
        let mut entries = [PvmfwConfEntry::default(); NUM_PVMFW_CONFIG_ENTRIES];

        for (i, (entry_len, padded_len)) in entry_sizes.iter().copied().enumerate() {
            if entry_len > padded_len || padded_len % PvmfwConfEntry::ALIGNMENT != 0 {
                return Err(Error::BadBufferSize.into());
            }
            entries[i].offset = total_size.try_into().map_err(Error::ArithmeticOverflow)?;
            entries[i].size = entry_len.try_into()?;
            total_size += padded_len;
        }
        Ok((entries, total_size.try_into().map_err(Error::ArithmeticOverflow)?))
    }

    const fn encode_pvmfw_config_version(major: u16, minor: u16) -> u32 {
        ((major as u32) << 16) | (minor as u32)
    }

    fn new(entry_sizes: &[(usize, usize)]) -> Result<Self> {
        if entry_sizes.len() != NUM_PVMFW_CONFIG_ENTRIES {
            return Err(Error::InvalidInput.into());
        }
        let (entries, total_size) = Self::make_config_entries(entry_sizes)?;
        Ok(Self {
            magic: Self::MAGIC,
            version: Self::encode_pvmfw_config_version(1, 2),
            flags: Self::DEFAULT_FLAGS,
            total_size,
            entries,
        })
    }
}

/// Write the pvmfw configuration to the output buffer. Creates the configuration header and appends
/// the configuration entries.
fn write_pvmfw_config<'a, 'b, T>(
    config_out: &mut [u8],
    ops: &mut impl GblOps<'a, 'b>,
    vendor_digest: &impl HashtreeDigest,
    host_fdt: &mut Fdt<T>,
) -> Result<usize>
where
    T: AsRef<[u8]> + AsMut<[u8]>,
{
    let (header_buf, entries) = split(config_out, PvmfwConfHeader::PADDED_SIZE)?;
    if header_buf.as_ptr().align_offset(PvmfwConfHeader::ALIGNMENT.into()) != 0 {
        return Err(Error::InvalidAlignment.into());
    }

    // Write pvmfw config entries
    let (ref_dt_len, ref_dt_padded_len, _rest) =
        pvmfw_build_reference_dt(entries, ops, vendor_digest, host_fdt)?;
    // Empty entries except reference dt
    let entry_sizes = [(0, 0), (0, 0), (0, 0), (ref_dt_len, ref_dt_padded_len)];

    // Finally, create header and write it with padding to the header buffer.
    let header = PvmfwConfHeader::new(&entry_sizes)?;
    let (header_buf, header_buf_pad) = split(header_buf, header.as_bytes().len())?;
    header_buf.copy_from_slice(header.as_bytes());
    header_buf_pad.fill(0u8);
    Ok(header.total_size.try_into()?)
}

/// Represents an object that may contain a hashtree digest.
pub trait HashtreeDigest {
    /// Returns the object's hashtree digest if it exists.
    fn digest(&self) -> Option<&[u8]>;
}

impl HashtreeDigest for SlotVerifyData<'_> {
    /// Extract the vendor hashtree digest from VB meta property.
    fn digest(&self) -> Option<&[u8]> {
        // In order to successfully boot a Microdroid pVM with a vendor partition, the bootloader
        // must add the hashtree digest of the vendor image as a device tree property value.
        // See details:
        // https://cs.android.com/android/platform/superproject/main/+/main:packages/modules/Virtualization/docs/microdroid_vendor_modules.md,
        const HASHTREE_DIGEST_PROPNAME: &str = "com.android.build.microdroid-vendor.root_digest";

        for data in self.vbmeta_data() {
            let part_name = data.partition_name().to_str().unwrap_or_default();
            if part_name == "vbmeta" || part_name == "vbmeta_vendor" {
                if let Some(digest) = data.get_property_value(HASHTREE_DIGEST_PROPNAME) {
                    return Some(digest);
                }
            }
        }
        None
    }
}

fn pad_entry_split_rest(buffer: &mut [u8], entry_size: usize) -> Result<(usize, &mut [u8])> {
    let padded_size = align_up(entry_size, PvmfwConfEntry::ALIGNMENT)?;
    let (padded_entry, rest) = split(buffer, padded_size)?;
    padded_entry[entry_size..].fill(0u8);
    Ok((padded_size, rest))
}

const REF_DT_AVF_PATH: &str = "/avf";
const HOST_DT_AVF_PATH: &str = "/avf/reference/avf";
const SK_PUB_KEY_PROP: &CStr = c"secretkeeper_public_key";
const VENDOR_HASH_PROP: &CStr = c"vendor_hashtree_descriptor_root_digest";

/// Write an FDT (the VM reference DT) to the output buffer and return its size, its padded size,
/// and the unused portion of the buffer.
fn pvmfw_build_reference_dt<'a, 'b, 'c, T, U>(
    output_buffer: &'c mut [u8],
    ops: &mut impl GblOps<'a, 'b>,
    vendor_digest: &U,
    host_dt: &mut Fdt<T>,
) -> Result<(usize, usize, &'c mut [u8])>
where
    T: AsMut<[u8]> + AsRef<[u8]>,
    U: HashtreeDigest,
{
    let mut ref_dt = Fdt::new_empty(&mut *output_buffer)?;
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
    let hashtree_digest = vendor_digest.digest();
    if let Some(digest) = hashtree_digest {
        ref_dt.set_property(REF_DT_AVF_PATH, VENDOR_HASH_PROP, digest)?;
        host_dt.set_property(HOST_DT_AVF_PATH, VENDOR_HASH_PROP, digest)?;
    }
    ref_dt.shrink_to_fit()?;
    let entry_size = ref_dt.header_ref()?.actual_size();
    let (entry_padded_size, rest) = pad_entry_split_rest(output_buffer, entry_size)?;
    Ok((entry_size, entry_padded_size, rest))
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
    Ok(())
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::constants::PAGE_SIZE;
    use crate::ops::test::{FakeGblOps, FakeGblOpsStorage};
    use libtestutils::AlignedBuffer;

    struct TestHashDigest<T: AsRef<[u8]>>(Option<T>);

    impl<T: AsRef<[u8]>> HashtreeDigest for TestHashDigest<T> {
        fn digest(&self) -> Option<&[u8]> {
            self.0.as_ref().map(|t| t.as_ref())
        }
    }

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

    #[test]
    fn test_pvmfw_place_in_memory() {
        let mut out_pvmfw_buf = AlignedBuffer::new(0x100000, PAGE_SIZE);
        let storage = FakeGblOpsStorage::default();
        let mut ops = FakeGblOps::new(&storage);
        let testdigest = TestHashDigest(Some([1, 2, 3, 4, 5]));
        let mut host_dt = Fdt::new_empty([0u8; 512]).unwrap();

        const FILL_VALUE: u8 = 0xAB;
        let mut pvmfw_partition = dummy_pvmfw_partition(FILL_VALUE);
        let used_bytes = pvmfw_place_in_memory(
            &mut out_pvmfw_buf,
            &mut ops,
            &mut pvmfw_partition,
            &testdigest,
            &mut host_dt,
        )
        .unwrap();

        assert!(used_bytes > PAGE_SIZE + PvmfwConfHeader::PADDED_SIZE);
        assert!(&out_pvmfw_buf[..0xc00].iter().all(|&b| b == FILL_VALUE));
    }

    #[test]
    fn test_pvmfw_place_in_memory_bad_header() {
        let mut out_pvmfw_buf = AlignedBuffer::new(0x100000, PAGE_SIZE);
        let storage = FakeGblOpsStorage::default();
        let mut ops = FakeGblOps::new(&storage);
        let testdigest = TestHashDigest(Some(&[][..]));
        let mut host_dt = Fdt::new_empty([0u8; 256]).unwrap();

        let mut pvmfw_partition = [0u8; 0x1000];
        assert!(pvmfw_place_in_memory(
            &mut out_pvmfw_buf,
            &mut ops,
            &mut pvmfw_partition,
            &testdigest,
            &mut host_dt,
        )
        .is_err());
    }

    #[test]
    fn test_pkvm_describe_pvmfw_resvmem() {
        let mut buf = AlignedBuffer::new(10, PAGE_SIZE);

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

        assert!(pkvm_describe_pvmfw_resvmem(&mut fdt, &mut buf).is_ok());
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
        assert_eq!(&reg_prop[..8], (buf.as_ptr() as usize).to_be_bytes());
        assert_eq!(&reg_prop[8..], buf.len().to_be_bytes());
    }

    #[test]
    fn test_write_pvmfw_config() {
        let mut buf = AlignedBuffer::new(1000, PAGE_SIZE);
        let storage = FakeGblOpsStorage::default();
        let mut ops = FakeGblOps::new(&storage);
        let testdigest = TestHashDigest(Some([1, 2, 3, 4, 5]));
        let mut host_dt = Fdt::new_empty([0u8; 256]).unwrap();

        let size = write_pvmfw_config(&mut buf, &mut ops, &testdigest, &mut host_dt).unwrap();
        let header: &PvmfwConfHeader = unsafe { &*(buf.as_ptr() as *const PvmfwConfHeader) };
        let expected_entries = [
            PvmfwConfEntry { offset: PvmfwConfHeader::PADDED_SIZE as u32, size: 0 },
            PvmfwConfEntry { offset: PvmfwConfHeader::PADDED_SIZE as u32, size: 0 },
            PvmfwConfEntry { offset: PvmfwConfHeader::PADDED_SIZE as u32, size: 0 },
            PvmfwConfEntry { offset: PvmfwConfHeader::PADDED_SIZE as u32, size: 151 },
        ];
        let expected_header = PvmfwConfHeader {
            magic: PvmfwConfHeader::MAGIC,
            version: PvmfwConfHeader::encode_pvmfw_config_version(1, 2),
            total_size: size as u32,
            flags: PvmfwConfHeader::DEFAULT_FLAGS,
            entries: expected_entries,
        };
        assert!(header == &expected_header);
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

    #[test]
    fn test_write_reference_dt() {
        let test_digest = [5u8; 64];
        let digest = TestHashDigest(Some(&test_digest));
        let sk_key = FakeGblOps::GBL_TEST_AVF_SECRET_KEEPER_PUBLIC_KEY;
        let mut ops = FakeGblOps::new(&[][..]);
        ops.avf_is_supported = true;

        let mut hostdt_buf = AlignedBuffer::new(1024, 8);
        let mut refdt_buf = AlignedBuffer::new(1024, 8);
        let mut hostdt = Fdt::new_empty(&mut hostdt_buf[..]).unwrap();
        hostdt.ensure_node("/a").unwrap();
        hostdt.ensure_node("/b").unwrap();

        let (ref_dt_size, ref_dt_padded_size, _) =
            pvmfw_build_reference_dt(&mut refdt_buf, &mut ops, &digest, &mut hostdt).unwrap();
        assert!(ref_dt_padded_size % 8 == 0);
        let refdt = Fdt::new(&refdt_buf[..ref_dt_size]).unwrap();

        assert_eq!(refdt.get_property(REF_DT_AVF_PATH, VENDOR_HASH_PROP).unwrap(), test_digest);
        assert_eq!(hostdt.get_property(HOST_DT_AVF_PATH, VENDOR_HASH_PROP).unwrap(), test_digest);
        assert_eq!(refdt.get_property(REF_DT_AVF_PATH, SK_PUB_KEY_PROP).unwrap(), sk_key);
        assert_eq!(hostdt.get_property(HOST_DT_AVF_PATH, SK_PUB_KEY_PROP).unwrap(), sk_key);
    }

    #[test]
    fn test_write_empty_reference_dt() {
        let digest = TestHashDigest::<[u8; 0]>(None);
        let mut ops = FakeGblOps::new(&[][..]);
        ops.avf_is_supported = false;

        let mut hostdt_buf = AlignedBuffer::new(1024, 8);
        let mut refdt_buf = AlignedBuffer::new(1024, 8);
        let mut hostdt = Fdt::new_empty(&mut hostdt_buf[..]).unwrap();

        let (ref_dt_size, ref_dt_padded_size, _) =
            pvmfw_build_reference_dt(&mut refdt_buf, &mut ops, &digest, &mut hostdt).unwrap();
        assert!(ref_dt_padded_size % 8 == 0);
        let refdt = Fdt::new(&refdt_buf[..ref_dt_size]).unwrap();

        refdt.get_property(REF_DT_AVF_PATH, VENDOR_HASH_PROP).unwrap_err();
        hostdt.get_property(HOST_DT_AVF_PATH, VENDOR_HASH_PROP).unwrap_err();
        refdt.get_property(REF_DT_AVF_PATH, SK_PUB_KEY_PROP).unwrap_err();
        hostdt.get_property(HOST_DT_AVF_PATH, SK_PUB_KEY_PROP).unwrap_err();
    }
}
