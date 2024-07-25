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

//! This file provides APIs for loading, verifying and booting Fuchsia/Zircon.

use crate::{ops::AddDeviceZbiItems, Error as GblError, GblOps, GblOpsError, Result as GblResult};
pub use abr::SlotIndex;
use core::mem::size_of;
use safemath::SafeNum;
use zbi::{ZbiContainer, ZbiFlags, ZbiHeader, ZbiType};
use zerocopy::{AsBytes, FromBytes, FromZeroes, Ref};

// The `reserve_memory_size` value in the test ZBI kernel.
// See `gen_zircon_test_images()` in libgbl/testdata/gen_test_data.py.
const TEST_KERNEL_RESERVED_MEMORY_SIZE: usize = 1024;
// The `entry` value in the test ZBI kernel.
// See `gen_zircon_test_images()` in libgbl/testdata/gen_test_data.py.
const TEST_KERNEL_ENTRY: usize = 2048;

/// Kernel load address alignment. Value taken from
/// https://fuchsia.googlesource.com/fuchsia/+/4f204d8a0243e84a86af4c527a8edcc1ace1615f/zircon/kernel/target/arm64/boot-shim/BUILD.gn#38
pub(crate) const ZIRCON_KERNEL_ALIGN: usize = 64 * 1024;

/// A helper for getting a subslice with an aligned address.
fn aligned_subslice(buffer: &mut [u8], alignment: usize) -> GblResult<&mut [u8]> {
    //&mut buffer[next_aligned_offset(buffer, 0, alignment)?..]
    let addr = SafeNum::from(buffer.as_ptr() as usize);
    let aligned_offset = (addr + alignment - 1) / alignment * alignment - addr;
    Ok(buffer.get_mut(aligned_offset.try_into()?..).ok_or(GblError::BufferTooSmall)?)
}

/// A helper for getting the total size of a ZBI container, including payload and header.
fn zbi_container_size(zbi: &[u8]) -> GblResult<usize> {
    let payload_length = ZbiContainer::parse(&zbi[..])?.get_payload_length_usize();
    Ok((SafeNum::from(payload_length) + size_of::<ZbiHeader>()).try_into()?)
}

/// A helper for getting the trailing unused portion of a ZBI container buffer.
///
/// Returns a tuple of used subslice and unused subslice
fn zbi_get_unused_buffer(zbi: &mut [u8]) -> GblResult<(&mut [u8], &mut [u8])> {
    let container_size = zbi_container_size(zbi)?;
    Ok(zbi.split_at_mut(container_size))
}

/// Represents the ZBI kernel header structure.
///
/// A ZBI kernel is a ZBi container where the first ZBI item is a kernel type item.
#[repr(C)]
#[derive(Debug, Default, Copy, Clone, FromBytes, AsBytes, FromZeroes)]
struct ZbiKernelHeader {
    container_header: ZbiHeader,
    zbi_item_header: ZbiHeader,
    pub entry: u64,
    pub reserve_memory_size: u64,
}

/// Relocates a ZBI kernel to a different buffer and returns the kernel entry offset.
fn relocate_kernel(kernel: &[u8], dest: &mut [u8]) -> GblResult<()> {
    if (dest.as_ptr() as usize % ZIRCON_KERNEL_ALIGN) != 0 {
        return Err(GblError::InvalidAlignment.into());
    }

    ZbiContainer::parse(&kernel[..])?.is_bootable()?;
    let kernel_header = Ref::<_, ZbiKernelHeader>::new_from_prefix(kernel)
        .ok_or(GblError::InvalidInput)?
        .0
        .into_ref();
    let kernel_size =
        SafeNum::from(2 * size_of::<ZbiHeader>()) + kernel_header.zbi_item_header.length;
    if dest.len() < usize::try_from(kernel_size + kernel_header.reserve_memory_size)? {
        return Err(GblError::BufferTooSmall.into());
    }

    dest[..kernel_size.try_into()?].clone_from_slice(&kernel[..kernel_size.try_into()?]);
    // Updates destination ZBI container/item header.
    let dest_kernel_header =
        Ref::<_, ZbiKernelHeader>::new_from_prefix(&mut dest[..]).unwrap().0.into_mut();
    dest_kernel_header.container_header.length =
        (kernel_size - size_of::<ZbiHeader>()).try_into()?;
    Ok(())
}

/// Relocate a ZBI kernel to the trailing unused buffer.
///
/// Returns the original kernel subslice, relocated kernel subslice, and kernel entry offset.
fn relocate_to_tail(kernel: &mut [u8]) -> GblResult<(&mut [u8], &mut [u8])> {
    let (original, relocated) = zbi_get_unused_buffer(kernel)?;
    let relocated = aligned_subslice(relocated, ZIRCON_KERNEL_ALIGN)?;
    relocate_kernel(original, relocated)?;
    Ok((original, relocated))
}

/// Helper for getting the slotted/slotless zircon partition name.
fn zircon_part_name(slot: Option<SlotIndex>) -> &'static str {
    match slot {
        Some(slot) => match slot {
            SlotIndex::A => "zircon_a",
            SlotIndex::B => "zircon_b",
            SlotIndex::R => "zircon_r",
        },
        _ => "zircon",
    }
}

/// Gets the ZBI command line string for the current slot.
fn slot_cmd_line(slot: SlotIndex) -> &'static str {
    match slot {
        SlotIndex::A => "zvb.current_slot=_a",
        SlotIndex::B => "zvb.current_slot=_b",
        SlotIndex::R => "zvb.current_slot=_r",
    }
}

/// `ZirconLoadedKernel` implements the `AddDeviceZbiItems` interface for adding device ZBI items
/// to loaded kernel.
struct ZirconLoadedKernel<'a>(&'a mut ZbiContainer<&'a mut [u8]>);

impl AddDeviceZbiItems for ZirconLoadedKernel<'_> {
    fn add(
        &mut self,
        zbi_type: u32,
        extra: u32,
        flags: u32,
        data: &[u8],
    ) -> Result<(), GblOpsError> {
        let zbi_type = zbi_type.try_into().map_err(|_| "Invalid ZBI type")?;
        let flags = ZbiFlags::from_bits(flags).ok_or("Invalid ZBI flags")?;
        Ok(self
            .0
            .create_entry_with_payload(zbi_type, extra, flags, data)
            .map_err(|_| GblOpsError(Some("Failed to add ZBI item to loaded kernel")))?)
    }
}

/// Loads and verifies a kernel of the given slot or slotless.
///
/// # Args
///
/// * `ops`: A reference to an object that implements `GblOps`.
/// * `slot`: None if slotless. Otherwise the target slot to boot.
/// * `load`: Buffer for loading the kernel.
///
/// On success returns a pair containing: 1. the slice of the ZBI container with device ZBI items
/// and 2. the slice of the relocated kernel at the tail.
pub fn zircon_load_verify<'a, G: GblOps>(
    ops: &mut G,
    slot: Option<SlotIndex>,
    load: &'a mut [u8],
) -> GblResult<(&'a mut [u8], &'a mut [u8])> {
    let load = aligned_subslice(load, ZIRCON_KERNEL_ALIGN)?;
    let zircon_part = zircon_part_name(slot);

    // Reads ZBI header to computes the total size of kernel.
    let mut zbi_header: ZbiHeader = Default::default();
    ops.read_from_partition_sync(zircon_part, 0, zbi_header.as_bytes_mut())?;
    let image_length = SafeNum::from(zbi_header.as_bytes_mut().len()) + zbi_header.length;

    // Reads the entire kernel
    let kernel = load.get_mut(..image_length.try_into()?).ok_or(GblError::BufferTooSmall)?;
    ops.read_from_partition_sync(zircon_part, 0, kernel)?;

    // TODO(b/334962583): Perform AVB verification.

    // Append additional ZBI items.
    let mut zbi_kernel = ZbiContainer::parse(&mut load[..])?;

    match slot {
        Some(slot) => {
            // Appends current slot item.
            zbi_kernel.create_entry_with_payload(
                ZbiType::CmdLine,
                0,
                ZbiFlags::default(),
                slot_cmd_line(slot).as_bytes(),
            )?;
        }
        _ => {}
    }

    // Appends device specific ZBI items.
    ops.zircon_add_device_zbi_items(&mut ZirconLoadedKernel(&mut zbi_kernel))?;

    // Relocates the kernel to the tail to reserved extra memory that the kernel may require.
    relocate_to_tail(&mut load[..])
}

/// Boots a loaded ZBI kernel
///
/// # Args
///
/// * `zbi_items`: A ZBI container for the ZBI items to pass to the kernel.
/// * `kernel`: The kernel that is already relocated.
///
/// # Returns
///
/// * Returns Err if `kernel` is not a ZBI kernel.
/// * The function does not return on success.
/// * In crate test, the `entry` field value is returned.
pub fn zircon_kernel_jump(zbi_items: &[u8], kernel: &[u8]) -> GblResult<usize> {
    let entry: usize = Ref::<_, ZbiKernelHeader>::new_from_prefix(&kernel[..])
        .ok_or(GblError::InvalidInput)?
        .0
        .into_ref()
        .entry
        .try_into()?;

    #[cfg(test)]
    {
        return Ok(entry);
    }

    #[cfg(not(test))]
    {
        #[cfg(target_arch = "aarch64")]
        {
            // SAFETY: This is currently used for demo and we assume images are provided valid.
            // Once AVB verification is implemented(TODO(b/334962583)) it will guarantee image
            // validity and thus safe to jump.
            unsafe { boot::aarch64::jump_zircon_el2_or_lower(kernel, entry, zbi_items) };
        }

        #[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
        {
            unimplemented!();
        }

        #[cfg(target_arch = "riscv64")]
        {
            unimplemented!();
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use std::{
        collections::{BTreeMap, BTreeSet},
        fs,
        path::Path,
    };

    pub(crate) const ZIRCON_A_ZBI_FILE: &str = "zircon_a.zbi";
    pub(crate) const ZIRCON_B_ZBI_FILE: &str = "zircon_b.zbi";
    pub(crate) const ZIRCON_R_ZBI_FILE: &str = "zircon_r.zbi";
    pub(crate) const ZIRCON_SLOTLESS_ZBI_FILE: &str = "zircon_slotless.zbi";

    /// Reads a data file under libgbl/testdata/
    pub(crate) fn read_test_data(file: &str) -> Vec<u8> {
        fs::read(Path::new(format!("external/gbl/libgbl/testdata/{}", file).as_str())).unwrap()
    }

    /// `TestZirconBootGblOps` implements `GblOps` for test.
    pub(crate) struct TestZirconBootGblOps {
        pub(crate) partitions: BTreeMap<&'static str, Vec<u8>>,
    }

    impl Default for TestZirconBootGblOps {
        fn default() -> Self {
            let partitions = BTreeMap::from([
                ("zircon_a", read_test_data(ZIRCON_A_ZBI_FILE)),
                ("zircon_b", read_test_data(ZIRCON_B_ZBI_FILE)),
                ("zircon_r", read_test_data(ZIRCON_R_ZBI_FILE)),
                ("zircon", read_test_data(ZIRCON_SLOTLESS_ZBI_FILE)),
            ]);
            Self { partitions }
        }
    }

    impl GblOps for TestZirconBootGblOps {
        async fn read_from_partition(
            &mut self,
            part: &str,
            off: u64,
            out: &mut [u8],
        ) -> Result<(), GblOpsError> {
            match self.partitions.get_mut(part) {
                Some(v) => Ok(out.clone_from_slice(&v[off.try_into().unwrap()..][..out.len()])),
                _ => Err(GblOpsError(Some("Test: No such partition"))),
            }
        }

        async fn write_to_partition(
            &mut self,
            part: &str,
            off: u64,
            data: &mut [u8],
        ) -> Result<(), GblOpsError> {
            match self.partitions.get_mut(part) {
                Some(v) => Ok(v[off.try_into().unwrap()..][..data.len()].clone_from_slice(data)),
                _ => Err(GblOpsError(Some("Test: No such partition"))),
            }
        }

        fn partition_size(&mut self, part: &str) -> Result<Option<u64>, GblOpsError> {
            Ok(self.partitions.get_mut(part).map(|v| v.len().try_into().unwrap()))
        }

        fn zircon_add_device_zbi_items(
            &mut self,
            ops: &mut impl AddDeviceZbiItems,
        ) -> Result<(), GblOpsError> {
            ops.add(ZbiType::CmdLine.into(), 0, ZbiFlags::default().bits(), b"test_zbi_item")
        }
    }

    // Helper object for allocating aligned buffer.
    pub(crate) struct AlignedBuffer {
        buffer: Vec<u8>,
        size: usize,
        alignment: usize,
    }

    impl AlignedBuffer {
        /// Allocates a buffer.
        pub(crate) fn new(size: usize, alignment: usize) -> Self {
            Self { buffer: vec![0u8; alignment + size - 1], size, alignment }
        }

        /// Allocates a buffer and initializes with data.
        pub(crate) fn new_with_data(data: &[u8], alignment: usize) -> Self {
            let mut res = Self::new(data.len(), alignment);
            res.get().clone_from_slice(data);
            res
        }

        /// Gets the buffer
        pub(crate) fn get(&mut self) -> &mut [u8] {
            &mut aligned_subslice(&mut self.buffer[..], self.alignment).unwrap()[..self.size]
        }
    }

    /// Normalizes a ZBI container by converting each ZBI item into raw bytes and storing them in
    /// an ordered set. The function is mainly used for comparing two ZBI containers have identical
    /// set of items, disregarding order.
    pub(crate) fn normalize_zbi(zbi: &[u8]) -> BTreeSet<Vec<u8>> {
        let zbi = ZbiContainer::parse(zbi).unwrap();
        BTreeSet::from_iter(zbi.iter().map(|v| {
            let mut hdr = *v.header;
            hdr.crc32 = 0; // ignores crc32 field.
            hdr.flags &= !ZbiFlags::CRC32.bits();
            [hdr.as_bytes(), v.payload.as_bytes()].concat()
        }))
    }

    /// Helper to append a command line ZBI item to a ZBI container
    pub(crate) fn append_cmd_line(zbi: &mut [u8], cmd: &[u8]) {
        let mut container = ZbiContainer::parse(zbi).unwrap();
        container.create_entry_with_payload(ZbiType::CmdLine, 0, ZbiFlags::default(), cmd).unwrap();
    }

    /// Helper for testing `zircon_load_verify`.
    fn test_load_verify<G: GblOps>(
        ops: &mut G,
        slot: Option<SlotIndex>,
        expected_zbi_items: &[u8],
        expected_kernel: &[u8],
    ) {
        // Test load buffer layout:
        // |  zircon_x.zbi + items| ~~ | relocated kernel + reserved |
        // | ---------- 64K -----------| ----------------------------|
        let sz = ZIRCON_KERNEL_ALIGN + expected_kernel.len() + TEST_KERNEL_RESERVED_MEMORY_SIZE;
        let mut load = AlignedBuffer::new(sz, ZIRCON_KERNEL_ALIGN);
        let (zbi_items, relocated) = zircon_load_verify(ops, slot, load.get()).unwrap();
        // Verifies loaded ZBI kernel/items
        assert_eq!(normalize_zbi(expected_zbi_items), normalize_zbi(zbi_items));
        // Verifies relocated kernel
        assert_eq!(normalize_zbi(expected_kernel), normalize_zbi(relocated));
        // Verifies extracted `entry` value.
        assert_eq!(zircon_kernel_jump(zbi_items, relocated).unwrap(), TEST_KERNEL_ENTRY);
    }

    #[test]
    fn test_zircon_load_verify_slotless() {
        let mut ops = TestZirconBootGblOps::default();
        let zbi = &read_test_data(ZIRCON_SLOTLESS_ZBI_FILE);
        let mut expected_kernel = AlignedBuffer::new_with_data(zbi, 8);
        // Adds extra bytes for device ZBI items.
        let mut expected_zbi_items = AlignedBuffer::new(zbi.len() + 1024, 8);
        expected_zbi_items.get()[..zbi.len()].clone_from_slice(zbi);
        append_cmd_line(expected_zbi_items.get(), b"test_zbi_item");
        test_load_verify(&mut ops, None, expected_zbi_items.get(), expected_kernel.get());
    }

    /// Helper for testing `zircon_load_verify` using A/B/R.
    fn test_load_verify_slotted_helper<G: GblOps>(ops: &mut G, slot: SlotIndex, zbi: &[u8]) {
        let mut expected_kernel = AlignedBuffer::new_with_data(zbi, 8);
        // Adds extra bytes for device ZBI items.
        let mut expected_zbi_items = AlignedBuffer::new(zbi.len() + 1024, 8);
        expected_zbi_items.get()[..zbi.len()].clone_from_slice(zbi);
        append_cmd_line(expected_zbi_items.get(), b"test_zbi_item");
        append_cmd_line(expected_zbi_items.get(), slot_cmd_line(slot).as_bytes());
        test_load_verify(ops, Some(slot), expected_zbi_items.get(), expected_kernel.get());
    }

    #[test]
    fn test_load_verify_slotted() {
        let mut ops = TestZirconBootGblOps::default();
        let zircon_a_zbi = &read_test_data(ZIRCON_A_ZBI_FILE);
        test_load_verify_slotted_helper(&mut ops, SlotIndex::A, zircon_a_zbi);

        let zircon_b_zbi = &read_test_data(ZIRCON_B_ZBI_FILE);
        test_load_verify_slotted_helper(&mut ops, SlotIndex::B, zircon_b_zbi);

        let zircon_r_zbi = &read_test_data(ZIRCON_R_ZBI_FILE);
        test_load_verify_slotted_helper(&mut ops, SlotIndex::R, zircon_r_zbi);
    }

    #[test]
    fn test_not_enough_buffer_for_reserved_memory() {
        let mut ops = TestZirconBootGblOps::default();
        let zbi = &read_test_data(ZIRCON_A_ZBI_FILE);
        let sz = ZIRCON_KERNEL_ALIGN + zbi.len() + TEST_KERNEL_RESERVED_MEMORY_SIZE - 1;
        let mut load = AlignedBuffer::new(sz, ZIRCON_KERNEL_ALIGN);
        assert!(zircon_load_verify(&mut ops, Some(SlotIndex::A), load.get()).is_err());
    }
}
