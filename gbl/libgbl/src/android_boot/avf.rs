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
use bootimg::BootImage;
use fdt::Fdt;
use liberror::Error;
use static_assertions::const_assert;

use crate::constants::PAGE_SIZE;
use crate::image_buffer::ImageBuffer;
use crate::partition::RAW_PARTITION_NAME_LEN;
use crate::{gbl_print, gbl_println, GblOps, Result};

pub const DEFAULT_PVMFW_PART_NAME_CSTR: &CStr = c"pvmfw";
pub const DEFAULT_PVMFW_PART_NAME: &str = "pvmfw";
const_assert!(DEFAULT_PVMFW_PART_NAME.len() < RAW_PARTITION_NAME_LEN - 2); // two bytes for suffix

type PartitionNameArray = ArrayString<{ RAW_PARTITION_NAME_LEN }>;

fn find_pvmfw_partition<'a, 'b>(
    ops: &mut impl GblOps<'a, 'b>,
) -> Result<(PartitionNameArray, usize)> {
    let mut partition_name = PartitionNameArray::from(DEFAULT_PVMFW_PART_NAME).unwrap();

    if let Ok(slot) = ops.get_current_slot() {
        write!(partition_name, "_{}", slot.suffix.0).map_err(|_| Error::BadBufferSize)?;
        if let Some(sz) = ops.partition_size(&partition_name)? {
            return Ok((partition_name, sz as usize));
        }
        partition_name.truncate(DEFAULT_PVMFW_PART_NAME.len());
    }

    if let Some(sz) = ops.partition_size(&partition_name)? {
        return Ok((partition_name, sz as usize));
    }

    // Fallback to _a slot
    partition_name.try_push_str("_a").map_err(|_| Error::BadBufferSize)?;
    if let Some(sz) = ops.partition_size(&partition_name)? {
        return Ok((partition_name, sz as usize));
    }
    Err(Error::NotFound.into())
}

/// Find and load entire pvmfw partition into given slice
pub fn preload_pvmfw_partition<'a, 'b, 'c>(
    ops: &mut impl GblOps<'a, 'b>,
    load: &'c mut [u8],
) -> Result<(&'c mut [u8], &'c mut [u8])> {
    match find_pvmfw_partition(ops) {
        Ok((name, size)) => {
            gbl_println!(ops, "AVF: found partition '{}' (size {:#02x})", name.as_str(), size);
            let (pvmfw_part, load) =
                load.split_at_mut_checked(size).ok_or(Error::BufferTooSmall(Some(size)))?;
            ops.read_from_partition_sync(name.as_str(), 0, pvmfw_part)?;
            Ok((pvmfw_part, load))
        }
        Err(e) if e == Error::NotFound.into() => {
            gbl_println!(ops, "AVF: pvmfw partition not found");
            Ok((&mut [][..], load))
        }
        Err(e) => {
            gbl_println!(ops, "AVF: error loading pvmfw partition {}", e);
            Err(e)
        }
    }
}

fn extract_pvmfw_bin<'a>(pvmfw_partition_buf: &'a [u8]) -> Result<&'a [u8]> {
    // pvmfw partition uses boot image header v3.
    // In the boot partition, the first page is reserved for the header,
    // kernel and ramdisk follow, aligned to 4k.
    const HEADER_SIZE: usize = 4096;
    let (pvmfw_header_buf, pvmfw_partition_buf) = pvmfw_partition_buf.split_at(HEADER_SIZE);

    // Read binary size, then extract it.
    let pvmfw_bin_size = match BootImage::parse(pvmfw_header_buf).map_err(Error::from)? {
        BootImage::V3(ref hdr) => hdr.kernel_size as usize,
        _ => return Err(Error::Unsupported.into()),
    };
    let (pvmfw_bin, _rest) = pvmfw_partition_buf.split_at(pvmfw_bin_size);
    Ok(pvmfw_bin)
}

fn is_aligned<T>(ptr: *const T, alignment: usize) -> bool {
    (ptr as usize) % alignment == 0
}

fn align_up(size: usize, alignment: usize) -> usize {
    assert_ne!(alignment, 0);
    (size + alignment - 1) / alignment * alignment
}

/// Places pvmfw firmware binary into reserved memory region
pub fn pvmfw_place_in_memory<'a, 'b, 'c>(
    ops: &mut impl GblOps<'a, 'b>,
    pvmfw_partition_buf: &'c [u8],
) -> Result<ImageBuffer<'b>> {
    const PVMFW_RESVMEM_NAME: &str = "pvmfw_data";
    const PVMFW_RESVMEM_SIZE: usize = 0x100000; // 1MB
    const_assert!(PVMFW_RESVMEM_SIZE % PAGE_SIZE == 0);

    let pvmfw_bin = extract_pvmfw_bin(pvmfw_partition_buf)?;
    let pvmfw_bin_size = pvmfw_bin.len();
    let pvmfw_bin_padded_size = align_up(pvmfw_bin_size, PAGE_SIZE);

    let mut target_buf =
        ops.get_image_buffer(PVMFW_RESVMEM_NAME, NonZeroUsize::new(PVMFW_RESVMEM_SIZE).unwrap())?;
    if pvmfw_bin_padded_size > target_buf.capacity() {
        return Err(Error::BadBufferSize.into());
    }

    // Initialize the buffer for pvmfw binary + padding
    let pvmfw_uninit = target_buf
        .as_mut()
        .get_mut(..pvmfw_bin_padded_size)
        .ok_or(Error::BufferTooSmall(Some(pvmfw_bin_padded_size)))?;
    if !is_aligned(pvmfw_uninit.as_ptr(), PAGE_SIZE) {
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
    const FDT_CELL_SIZE: usize = 4; // 4 bytes per cell
    const MAX_REG_CELLS: usize = core::mem::size_of::<usize>() * 2 / FDT_CELL_SIZE;

    // Determine the number of u32 cells for 'reg' address and size
    let fdt_get_prop_u32 = |path: &str, propname: &CStr| -> Option<u32> {
        let cells = fdt.get_property(path, propname).ok()?;
        Some(u32::from_be_bytes(cells.try_into().ok()?))
    };
    let mut addr_cells = 2u32; // Default per DT spec
    let mut size_cells = 1u32; // Default per DT spec

    for (p, _) in PVMFW_RESVMEM_PATH.match_indices("/") {
        let parent_path = &PVMFW_RESVMEM_PATH[..if p > 0 { p } else { 1 }]; // fix for root path
        addr_cells = fdt_get_prop_u32(parent_path, c"#address-cells").unwrap_or(addr_cells);
        size_cells = fdt_get_prop_u32(parent_path, c"#size-cells").unwrap_or(size_cells);
    }

    let addr_bytes = addr_cells as usize * FDT_CELL_SIZE;
    let size_bytes = size_cells as usize * FDT_CELL_SIZE;

    // Make sure address and size fit in MAX_REG_CELLS
    if (addr_cells + size_cells) as usize > MAX_REG_CELLS {
        return Err(Error::BadBufferSize.into());
    }

    // Serialize region address and size, and write DT node properties
    let mut resvmem_encoded = [0u8; MAX_REG_CELLS * FDT_CELL_SIZE];
    let resvmem_addr = (buffer.as_ref().as_ptr() as usize).to_be_bytes();
    resvmem_encoded[addr_bytes - resvmem_addr.len()..addr_bytes].copy_from_slice(&resvmem_addr);
    let resvmem_size = buffer.capacity().to_be_bytes();
    resvmem_encoded[addr_bytes + size_bytes - resvmem_size.len()..addr_bytes + size_bytes]
        .copy_from_slice(&resvmem_size);

    fdt.set_property(PVMFW_RESVMEM_PATH, c"compatible", b"linux,pkvm-guest-firmware-memory\0")?;
    fdt.set_property(PVMFW_RESVMEM_PATH, c"reg", &resvmem_encoded[..addr_bytes + size_bytes])?;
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
        let (name, size) = find_pvmfw_partition(&mut ops).unwrap();
        assert_eq!(name.as_str(), "pvmfw_a");
        assert_eq!(size, PART_SIZE);

        let storage = make_pvmfw_storage(c"pvmfw");
        let mut ops = make_test_ops('a', &storage);
        let (name, size) = find_pvmfw_partition(&mut ops).unwrap();
        assert_eq!(name.as_str(), "pvmfw");
        assert_eq!(size, PART_SIZE);

        let storage = make_pvmfw_storage(c"pvmfw_b");
        let mut ops = make_test_ops('a', &storage);
        assert!(find_pvmfw_partition(&mut ops).is_err());
    }

    #[test]
    fn test_preload_pvmfw_partition() {
        let mut storage = FakeGblOpsStorage::default();
        storage.add_raw_device(c"pvmfw_a", [0xABu8; PART_SIZE]);
        let mut ops = make_test_ops('a', &storage);

        let mut buffer = [0u8; 2 * PART_SIZE];
        let (part, rest) = preload_pvmfw_partition(&mut ops, &mut buffer[..]).unwrap();
        assert!(part.iter().all(|&b| b == 0xABu8));
        assert!(part.len() == PART_SIZE);
        assert!(rest.iter().all(|&b| b == 0u8));
    }

    #[test]
    fn test_preload_pvmfw_partition_missing() {
        let storage = FakeGblOpsStorage::default();
        let mut ops = make_test_ops('a', &storage);

        let mut buffer = [0u8; 2 * PART_SIZE];
        let (part, rest) = preload_pvmfw_partition(&mut ops, &mut buffer[..]).unwrap();
        assert!(part.len() == 0);
        assert!(rest.iter().all(|&b| b == 0u8));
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

    #[test]
    fn test_pvmfw_place_in_memory() {
        let storage = FakeGblOpsStorage::default();
        let mut ops = FakeGblOps::new(&storage);

        let mut pvmfw_buf_aligned = AlignedBuffer::new(0x100000, 0x1000);
        let pvmfw_buf_image = ImageBuffer::new(as_uninit_mut(pvmfw_buf_aligned.as_mut()));
        let mut list = LinkedList::<ImageBuffer>::new();
        list.push_back(pvmfw_buf_image);

        ops.image_buffers = HashMap::new();
        ops.image_buffers.insert("pvmfw_data".into(), list);

        const FILL_VALUE: u8 = 0xAB;
        let mut pvmfw_partition = dummy_pvmfw_partition(FILL_VALUE);
        let reg = pvmfw_place_in_memory(&mut ops, &mut pvmfw_partition).unwrap();
        let used_bytes = reg.used();

        assert_eq!(used_bytes.len(), 4096);
        assert!(&used_bytes[..0xc00].iter().all(|&b| b == FILL_VALUE));
        assert!(&used_bytes[0xc00..].iter().all(|&b| b == 0u8));

        let mut pvmfw_partition = [0u8; 0x1000];
        assert!(pvmfw_place_in_memory(&mut ops, &mut pvmfw_partition).is_err());
    }

    const MIN_DT: &'static [u8] = &[
        0xd0, 0x0d, 0xfe, 0xed, 0x00, 0x00, 0x00, 0x83, 0x00, 0x00, 0x00, 0x38, 0x00, 0x00, 0x00,
        0x68, 0x00, 0x00, 0x00, 0x28, 0x00, 0x00, 0x00, 0x11, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x1b, 0x00, 0x00, 0x00, 0x30, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x04, 0x00, 0x00,
        0x00, 0x0f, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x09, 0x23,
        0x61, 0x64, 0x64, 0x72, 0x65, 0x73, 0x73, 0x2d, 0x63, 0x65, 0x6c, 0x6c, 0x73, 0x00, 0x23,
        0x73, 0x69, 0x7a, 0x65, 0x2d, 0x63, 0x65, 0x6c, 0x6c, 0x73, 0x00,
    ];

    #[test]
    fn test_pkvm_describe_pvmfw_resvmem() {
        let mut buf = [0u8; 10];
        let buf_uninit = unsafe { &mut *(&mut buf[..] as *mut [u8] as *mut [MaybeUninit<u8>]) };
        let imbuf = ImageBuffer::new(buf_uninit);

        let init = MIN_DT.to_vec();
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
