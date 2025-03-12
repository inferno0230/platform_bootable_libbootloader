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

use core::ffi::CStr;
use core::fmt::Write;
use core::mem::MaybeUninit;
use core::num::NonZeroUsize;

use arrayvec::ArrayString;
use fdt::{fdt_encode_cell_sized_property, Fdt};
use liberror::Error;
use static_assertions::const_assert;

use crate::constants::PAGE_SIZE;
use crate::image_buffer::ImageBuffer;
use crate::partition::RAW_PARTITION_NAME_LEN;
use crate::{GblOps, Result};

use super::load::BootImageV3Info;

pub const DEFAULT_PVMFW_PART_NAME_CSTR: &CStr = c"pvmfw";
pub const DEFAULT_PVMFW_PART_NAME: &str = "pvmfw";
const_assert!(DEFAULT_PVMFW_PART_NAME.len() < RAW_PARTITION_NAME_LEN - 2); // two bytes for suffix

type PartitionNameArray = ArrayString<{ RAW_PARTITION_NAME_LEN }>;

/// Find the name of the pvmfw partition in the system
pub fn find_pvmfw_partition<'a, 'b>(ops: &mut impl GblOps<'a, 'b>) -> Result<PartitionNameArray> {
    let mut partition_name = PartitionNameArray::from(DEFAULT_PVMFW_PART_NAME).unwrap();

    if let Ok(slot) = ops.get_current_slot() {
        write!(partition_name, "_{}", slot.suffix.0).map_err(|_| Error::BadBufferSize)?;
        if ops.partition_size(&partition_name)?.is_some() {
            return Ok(partition_name);
        }
        partition_name.truncate(DEFAULT_PVMFW_PART_NAME.len());
    }
    if ops.partition_size(&partition_name)?.is_some() {
        return Ok(partition_name);
    }
    // Fallback to _a slot
    partition_name.try_push_str("_a").map_err(|_| Error::BadBufferSize)?;
    Ok(partition_name)
}

const fn align_up(size: usize, alignment: NonZeroUsize) -> usize {
    (size + alignment.get() - 1) / alignment.get() * alignment.get()
}

/// Places pvmfw firmware binary into reserved memory region
pub fn pvmfw_place_in_memory<'a, 'b, 'c>(
    ops: &mut impl GblOps<'a, 'b>,
    pvmfw_partition_buf: &'c [u8],
) -> Result<ImageBuffer<'b>> {
    const PVMFW_RESVMEM_NAME: &str = "pvmfw_data";
    const PVMFW_RESVMEM_SIZE: usize = 0x100000; // 1MB
    const_assert!(PVMFW_RESVMEM_SIZE % PAGE_SIZE == 0);

    // Parse the partition header an extract the pvmfw binary
    let info = BootImageV3Info::new(pvmfw_partition_buf)?;
    let pvmfw_bin =
        pvmfw_partition_buf.get(info.kernel_range.clone()).ok_or(Error::BadBufferSize)?;
    let pvmfw_bin_size = pvmfw_bin.len();
    let pvmfw_bin_padded_size = align_up(pvmfw_bin_size, PAGE_SIZE.try_into().unwrap());

    let mut target_buf =
        ops.get_image_buffer(PVMFW_RESVMEM_NAME, PVMFW_RESVMEM_SIZE.try_into().unwrap())?;
    if pvmfw_bin_padded_size > target_buf.capacity() {
        return Err(Error::BadBufferSize.into());
    }

    // Initialize the buffer for pvmfw binary + padding
    let pvmfw_uninit = target_buf
        .as_mut()
        .get_mut(..pvmfw_bin_padded_size)
        .ok_or(Error::BufferTooSmall(Some(pvmfw_bin_padded_size)))?;
    if pvmfw_uninit.as_ptr().align_offset(PAGE_SIZE) != 0 {
        return Err(Error::InvalidAlignment.into());
    }
    MaybeUninit::fill(pvmfw_uninit, 0u8);
    // SAFETY: successfully initialized buffer by writing zeroes
    unsafe { target_buf.advance_used(pvmfw_bin_padded_size) }?;

    // Copy the pvmfw binary to the start of the buffer, it's already zero-padded
    target_buf.used_mut()[..pvmfw_bin_size].copy_from_slice(pvmfw_bin);

    Ok(target_buf)
}

/// Add a device tree node describing pvmfw memory carveout. This is default behavior, required for
/// pKVM, and can be overridden for other hypervisors by removing the
/// `/reserved-memory/pkvm_guest_firmware` node in `ops.fixup_device_tree`.
pub fn pkvm_describe_pvmfw_resvmem<'a, 'b, T>(
    fdt: &'a mut Fdt<T>,
    buffer: &ImageBuffer<'b>,
) -> Result<()>
where
    T: AsMut<[u8]> + AsRef<[u8]>,
{
    const PVMFW_RESVMEM_PATH: &str = "/reserved-memory/pkvm_guest_firmware";
    const MAX_REG_CELLS: usize = 8;
    const FDT_CELL_SIZE: usize = 4;
    let mut reg_buf = [0u8; MAX_REG_CELLS * FDT_CELL_SIZE];

    // Determine the number of u32 cells for 'reg' address and size
    let mut addr_cells = 2u32; // Default per DT spec
    let mut size_cells = 1u32; // Default per DT spec

    for (p, _) in PVMFW_RESVMEM_PATH.match_indices("/") {
        let parent_path = &PVMFW_RESVMEM_PATH[..if p > 0 { p } else { 1 }]; // fix for root path
        addr_cells = fdt
            .get_property_iter_u32(parent_path, c"#address-cells")
            .map_or(addr_cells, |mut it| it.next().unwrap_or(addr_cells));
        size_cells = fdt
            .get_property_iter_u32(parent_path, c"#size-cells")
            .map_or(size_cells, |mut it| it.next().unwrap_or(size_cells));
    }
    let reg_prop_size = (addr_cells + size_cells) as usize * FDT_CELL_SIZE;

    // Make sure address and size fit in MAX_REG_CELLS
    if reg_prop_size > reg_buf.len() {
        return Err(Error::BadBufferSize.into());
    }

    // Serialize region address and size, and write DT node properties
    fdt_encode_cell_sized_property(
        &[addr_cells, size_cells],
        &[(buffer.as_ref().as_ptr() as usize), buffer.capacity()],
        &mut reg_buf[..reg_prop_size],
    )?;

    fdt.set_property(PVMFW_RESVMEM_PATH, c"compatible", b"linux,pkvm-guest-firmware-memory\0")?;
    fdt.set_property(PVMFW_RESVMEM_PATH, c"reg", &reg_buf[..reg_prop_size])?;
    fdt.set_property(PVMFW_RESVMEM_PATH, c"no-map", &[])?;
    Ok(())
}

#[cfg(test)]
mod test {
    use core::mem::MaybeUninit;
    use std::collections::{HashMap, LinkedList};

    use gbl_storage::as_uninit_mut;

    use crate::{
        ops::test::{slot, FakeGblOps, FakeGblOpsStorage},
        tests::AlignedBuffer,
    };

    use super::*;

    const PART_SIZE: usize = 4096;

    fn make_pvmfw_storage(part_name: &CStr) -> FakeGblOpsStorage {
        let mut storage = FakeGblOpsStorage::default();
        storage.add_raw_device(part_name, [0u8; PART_SIZE]);
        storage
    }

    fn make_test_ops(suffix: char, storage: &FakeGblOpsStorage) -> FakeGblOps {
        let mut ops = FakeGblOps::new(&storage);
        ops.current_slot = Some(Ok(slot(suffix)));
        ops
    }

    #[test]
    fn test_find_pvmfw_partition() {
        let storage = make_pvmfw_storage(c"pvmfw_a");
        let mut ops = make_test_ops('a', &storage);
        let name = find_pvmfw_partition(&mut ops).unwrap();
        assert_eq!(name.as_str(), "pvmfw_a");

        let storage = make_pvmfw_storage(c"pvmfw");
        let mut ops = make_test_ops('a', &storage);
        let name = find_pvmfw_partition(&mut ops).unwrap();
        assert_eq!(name.as_str(), "pvmfw");

        let storage = make_pvmfw_storage(c"pvmfw_b");
        let mut ops = make_test_ops('a', &storage);
        let name = find_pvmfw_partition(&mut ops).unwrap();
        assert_eq!(name.as_str(), "pvmfw_a");
    }

    fn dummy_pvmfw_partition(fill_value: u8) -> [u8; 8192] {
        const HEADER_SIZE: usize = 4096;
        let header_v3 = [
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
        let mut partition = [0u8; 8192];
        partition[..header_v3.len()].copy_from_slice(&header_v3);
        partition[HEADER_SIZE..HEADER_SIZE + 0xc00].fill(fill_value);
        partition
    }

    fn add_image_buffer<'a, 'b: 'a>(ops: &mut FakeGblOps<'_, 'a>, buf: &'b mut AlignedBuffer) {
        let buf_image = ImageBuffer::new(as_uninit_mut(buf.as_mut()));
        let mut list = LinkedList::<ImageBuffer>::new();
        list.push_back(buf_image);
        ops.image_buffers = HashMap::new();
        ops.image_buffers.insert("pvmfw_data".into(), list);
    }

    #[test]
    fn test_pvmfw_place_in_memory() {
        let mut pvmfw_buf_aligned = AlignedBuffer::new(0x100000, 0x1000);
        let storage = FakeGblOpsStorage::default();
        let mut ops = FakeGblOps::new(&storage);
        add_image_buffer(&mut ops, &mut pvmfw_buf_aligned);

        const FILL_VALUE: u8 = 0xAB;
        let mut pvmfw_partition = dummy_pvmfw_partition(FILL_VALUE);
        let reg = pvmfw_place_in_memory(&mut ops, &mut pvmfw_partition).unwrap();
        let used_bytes = reg.used();

        assert_eq!(used_bytes.len(), 4096);
        assert!(&used_bytes[..0xc00].iter().all(|&b| b == FILL_VALUE));
        assert!(&used_bytes[0xc00..].iter().all(|&b| b == 0u8));
    }

    #[test]
    fn test_pvmfw_place_in_memory_bad_header() {
        let mut pvmfw_buf_aligned = AlignedBuffer::new(0x100000, 0x1000);
        let storage = FakeGblOpsStorage::default();
        let mut ops = FakeGblOps::new(&storage);
        add_image_buffer(&mut ops, &mut pvmfw_buf_aligned);

        let mut pvmfw_partition = [0u8; 0x1000];
        assert!(pvmfw_place_in_memory(&mut ops, &mut pvmfw_partition).is_err());
    }

    #[test]
    fn test_pkvm_describe_pvmfw_resvmem() {
        let mut buf = [0u8; 10];
        let buf_uninit = unsafe { &mut *(&mut buf[..] as *mut [u8] as *mut [MaybeUninit<u8>]) };
        let imbuf = ImageBuffer::new(buf_uninit);

        let init = include_bytes!("../../../libgbl/testdata/min_dt.dtb").to_vec();
        let mut fdt_buf = vec![0u8; init.len() + 512];
        let mut fdt = Fdt::new_from_init(&mut fdt_buf[..], &init[..]).unwrap();

        assert_eq!(fdt.get_property("/", c"#address-cells").unwrap(), &[0x0, 0x0, 0x0, 0x2]);
        assert_eq!(fdt.get_property("/", c"#size-cells").unwrap(), &[0x0, 0x0, 0x0, 0x2]);
        assert!(fdt.get_property("/reserved-memory/pkvm_guest_firmware", c"reg").is_err());

        assert!(pkvm_describe_pvmfw_resvmem(&mut fdt, &imbuf).is_ok());
        assert_eq!(
            fdt.get_property("/reserved-memory/pkvm_guest_firmware", c"compatible").unwrap(),
            b"linux,pkvm-guest-firmware-memory\0",
        );
        assert_eq!(
            fdt.get_property("/reserved-memory/pkvm_guest_firmware", c"no-map").unwrap(),
            &[]
        );
        let reg_prop = fdt.get_property("/reserved-memory/pkvm_guest_firmware", c"reg").unwrap();
        assert_eq!(&reg_prop[..8], (imbuf.as_ref().as_ptr() as usize).to_be_bytes());
        assert_eq!(&reg_prop[8..], imbuf.capacity().to_be_bytes());
    }
}
