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

use crate::{add, mul, sub, BlockDevice, Result, StorageError, WriteBuffer};
use core::default::Default;
use crc32fast::Hasher;
use zerocopy::{AsBytes, FromBytes, LayoutVerified};

const GPT_GUID_LEN: usize = 16;

#[repr(C, packed)]
#[derive(Debug, Default, Copy, Clone, FromBytes, AsBytes)]
struct GptHeader {
    pub magic: u64,
    pub revision: u32,
    pub size: u32,
    pub crc32: u32,
    pub reserved0: u32,
    pub current: u64,
    pub backup: u64,
    pub first: u64,
    pub last: u64,
    pub guid: [u8; GPT_GUID_LEN],
    pub entries: u64,
    pub entries_count: u32,
    pub entries_size: u32,
    pub entries_crc: u32,
}

/// GptEntry is the partition entry data structure in the GPT.
#[repr(C)]
#[derive(Debug, Copy, Clone, FromBytes, AsBytes)]
pub struct GptEntry {
    pub part_type: [u8; GPT_GUID_LEN],
    pub guid: [u8; GPT_GUID_LEN],
    pub first: u64,
    pub last: u64,
    pub flags: u64,
    pub name: [u16; 36],
}

impl GptEntry {
    /// Return the size is in number of blocks of the partition entry
    fn blocks(&self) -> Result<usize> {
        add(sub(self.last as usize, self.first as usize)?, 1)
    }

    /// Check if this is a "NULL" entry. The first of such entry marks the end of partition entries
    /// list.
    fn is_null(&self) -> bool {
        self.first == 0 && self.last == 0
    }
}

impl core::fmt::Display for GptEntry {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        // Format: partition name: "abc", [first, last]: [123, 456]
        write!(f, "partition name: \"")?;
        for val in self.name {
            if val == 0 {
                break;
            }
            write!(f, "{}", char::from_u32(val as u32).get_or_insert('?'))?;
        }
        write!(f, "\", [first, last]: [{}, {}]", self.first, self.last)
    }
}

// Raise to 8-byte alignment same as `GptEntry` so that it can be safely parsed.
#[repr(C, align(8))]
#[derive(Debug, Copy, Clone)]
struct GptEntries {
    raw: [u8; core::mem::size_of::<GptEntry>() * 128],
}

/// Cast a bytes slice into a GptHeader structure
fn as_gpt_header(bytes: &mut [u8]) -> &mut GptHeader {
    LayoutVerified::<_, GptHeader>::new(bytes).unwrap().into_mut()
}

/// Validate a GPT header.
fn validate_gpt(header: &mut [u8], entries: &[u8]) -> bool {
    if as_gpt_header(header).magic != 0x5452415020494645 {
        return false;
    }
    let crc32_expected = as_gpt_header(header).crc32;
    as_gpt_header(header).crc32 = 0;
    let crc32_actual = crc32(header);
    as_gpt_header(header).crc32 = crc32_expected;
    crc32_actual == crc32_expected && as_gpt_header(header).entries_crc == crc32(entries)
}

/// Update the crc32 value of a GPT header.
fn update_header_crc(header: &mut [u8]) {
    as_gpt_header(header).crc32 = 0;
    as_gpt_header(header).crc32 = crc32(header);
}

/// An object that hosts the GPT information parsed from `gpt_sync()`.
///
/// Note that this is a ~34K size data structure. Use care when placing the structure on stack.
#[derive(Debug, Copy, Clone)]
pub struct Gpt {
    /// If the Gpt is valid or not.
    valid: bool,
    /// Number of valid GPT partition entries.
    num_valid_entries: usize,
    /// Raw bytes of primary GPT header.
    primary_header: [u8; core::mem::size_of::<GptHeader>()],
    /// Raw bytes of primary GPT entries.
    primary_entries: GptEntries,
    /// Raw bytes of secondary GPT header.
    secondary_header: [u8; core::mem::size_of::<GptHeader>()],
    /// Raw bytes of secondary GPT entries.
    secondary_entries: GptEntries,
}

impl Gpt {
    /// Return the list of GPT entries.
    ///
    /// If the object does not contain a valid GPT, the method returns Error.
    pub fn entries(&self) -> Result<&[GptEntry]> {
        self.check_valid()?;
        Ok(&LayoutVerified::<_, [GptEntry]>::new_slice(&self.primary_entries.raw[..])
            .unwrap()
            .into_slice()[..self.num_valid_entries])
    }

    /// Search for a partition entry.
    ///
    /// If partition doesn't exist, the method returns `Ok(None)`.
    ///
    /// If the object does not contain a valid GPT, the method returns Error.
    pub fn find_partition(&self, part: &str) -> Result<Option<&GptEntry>> {
        for entry in self.entries()? {
            if entry.is_null() {
                break;
            }

            // simplified utf16 string matching
            if part.len() > entry.name.len()
                || entry.name[part.len()] != 0
                || !part.chars().zip(entry.name.iter()).all(|(lhs, rhs)| lhs as u16 == *rhs)
            {
                continue;
            }
            return Ok(Some(entry));
        }
        Ok(None)
    }

    /// Check whether the Gpt has been initialized.
    fn check_valid(&self) -> Result<()> {
        match self.valid {
            true => Ok(()),
            false => Err(StorageError::InvalidInput),
        }
    }

    /// Load and sync GPT from a block device.
    fn load_and_sync(
        &mut self,
        blk_dev: &mut (impl BlockDevice + ?Sized),
        scratch: &mut [u8],
    ) -> Result<()> {
        self.valid = false;

        let block_size = blk_dev.block_size();
        let total_blocks = blk_dev.num_blocks();

        let primary_header_blk = 1;
        let primary_header_pos = block_size;
        let primary_entries_blk = 2;
        let primary_entries_pos = mul(primary_entries_blk, block_size)?;

        let secondary_header_blk = sub(total_blocks, 1)?;
        let secondary_header_pos = mul(secondary_header_blk, block_size)?;
        let secondary_entries_blk = sub(total_blocks, 33)?;
        let secondary_entries_pos = mul(secondary_entries_blk, block_size)?;

        // Load primary
        blk_dev.read(primary_header_pos, &mut self.primary_header, scratch)?;
        blk_dev.read(primary_entries_pos, &mut self.primary_entries.raw, scratch)?;
        // Load secondary
        blk_dev.read(secondary_header_pos, &mut self.secondary_header, scratch)?;
        blk_dev.read(secondary_entries_pos, &mut self.secondary_entries.raw, scratch)?;

        if !validate_gpt(&mut self.primary_header, &self.primary_entries.raw) {
            if !validate_gpt(&mut self.secondary_header, &self.secondary_entries.raw) {
                return Err(StorageError::NoValidGpt);
            }

            // Restore to primary
            self.primary_header.clone_from_slice(&self.secondary_header);
            self.primary_entries.raw.clone_from_slice(&self.secondary_entries.raw);
            as_gpt_header(&mut self.primary_header).current = primary_header_blk as u64;
            as_gpt_header(&mut self.primary_header).backup = secondary_header_blk as u64;
            as_gpt_header(&mut self.primary_header).entries = primary_entries_blk as u64;
            update_header_crc(&mut self.primary_header);
            blk_dev.write(primary_header_pos, &mut self.primary_header[..], scratch)?;
            blk_dev.write(primary_entries_pos, &mut self.primary_entries.raw[..], scratch)?;
        } else if !validate_gpt(&mut self.secondary_header, &self.secondary_entries.raw) {
            // Restore to secondary
            self.secondary_header.clone_from_slice(&self.primary_header);
            self.secondary_entries.raw.clone_from_slice(&self.primary_entries.raw);
            as_gpt_header(&mut self.secondary_header).current = secondary_header_blk as u64;
            as_gpt_header(&mut self.secondary_header).backup = primary_header_blk as u64;
            as_gpt_header(&mut self.secondary_header).entries = secondary_entries_blk as u64;
            update_header_crc(&mut self.secondary_header);
            blk_dev.write(secondary_header_pos, &mut self.secondary_header[..], scratch)?;
            blk_dev.write(secondary_entries_pos, &mut self.secondary_entries.raw[..], scratch)?;
        }
        self.valid = true;
        // Calculate actual number of GPT entries by finding the first invalid entry.
        let entries = LayoutVerified::<_, [GptEntry]>::new_slice(&self.primary_entries.raw[..])
            .unwrap()
            .into_slice();
        self.num_valid_entries = match entries.iter().position(|e| e.is_null()) {
            Some(idx) => idx,
            _ => self.entries()?.len(),
        };
        Ok(())
    }
}

/// Wrapper of gpt.load_and_sync for use in the root module (lib.rs).
pub fn gpt_sync(
    blk_dev: &mut (impl BlockDevice + ?Sized),
    gpt: &mut Gpt,
    scratch: &mut [u8],
) -> Result<()> {
    gpt.load_and_sync(blk_dev, scratch)
}

/// Check if a relative offset/len into a partition overflows and returns the absolute offset.
fn check_offset(
    blk_dev: &mut (impl BlockDevice + ?Sized),
    entry: &GptEntry,
    offset: usize,
    len: usize,
) -> Result<usize> {
    match add(offset, len)? <= mul(entry.blocks()?, blk_dev.block_size())? {
        true => Ok(add(mul(entry.first as usize, blk_dev.block_size())?, offset)?),
        false => Err(StorageError::OutOfRange),
    }
}

/// Read GPT partition. Library internal helper for BlockDevice::read_gpt().
pub fn read_gpt(
    blk_dev: &mut (impl BlockDevice + ?Sized),
    gpt: &Gpt,
    part_name: &str,
    offset: usize,
    out: &mut [u8],
    scratch: &mut [u8],
) -> Result<()> {
    match gpt.find_partition(part_name) {
        Ok(Some(e)) => {
            let abs_offset = check_offset(blk_dev, e, offset, out.len())?;
            blk_dev.read(abs_offset, out, scratch)
        }
        _ => Err(StorageError::NotExist),
    }
}

/// Write GPT partition. Library internal helper for BlockDevice::write_gpt().
pub fn write_gpt<B>(
    blk_dev: &mut (impl BlockDevice + ?Sized),
    gpt: &Gpt,
    part_name: &str,
    offset: usize,
    mut data: B,
    scratch: &mut [u8],
) -> Result<()>
where
    B: WriteBuffer,
{
    match gpt.find_partition(part_name) {
        Ok(Some(e)) => {
            let abs_offset = check_offset(blk_dev, e, offset, data.data_len()?)?;
            blk_dev.write(abs_offset, data, scratch)
        }
        _ => Err(StorageError::NotExist),
    }
}

impl Default for Gpt {
    fn default() -> Self {
        Self {
            valid: false,
            num_valid_entries: 0,
            primary_header: [0u8; core::mem::size_of::<GptHeader>()],
            primary_entries: GptEntries { raw: [0u8; core::mem::size_of::<GptEntry>() * 128] },
            secondary_header: [0u8; core::mem::size_of::<GptHeader>()],
            secondary_entries: GptEntries { raw: [0u8; core::mem::size_of::<GptEntry>() * 128] },
        }
    }
}

fn crc32(data: &[u8]) -> u32 {
    let mut hasher = Hasher::new();
    hasher.update(data);
    hasher.finalize()
}

#[cfg(test)]
mod test {
    use super::*;

    use crate::required_scratch_size;
    use crate::test::TestBlockDevice;

    struct GptBlockDevice {
        pub blk: TestBlockDevice,
        pub num_writes: usize,
    }

    impl BlockDevice for GptBlockDevice {
        fn block_size(&mut self) -> usize {
            self.blk.block_size()
        }

        fn num_blocks(&mut self) -> usize {
            self.blk.num_blocks()
        }

        fn alignment(&mut self) -> usize {
            self.blk.alignment()
        }

        fn read_blocks(&mut self, blk_offset: usize, out: &mut [u8]) -> bool {
            self.blk.read_blocks(blk_offset, out)
        }

        fn write_blocks(&mut self, blk_offset: usize, data: &[u8]) -> bool {
            self.num_writes += 1;
            self.blk.write_blocks(blk_offset, data)
        }
    }

    // Helper to create a block device and a scratch
    fn gpt_device(data: &[u8]) -> (GptBlockDevice, Vec<u8>) {
        let mut blk_dev =
            GptBlockDevice { blk: TestBlockDevice::new_with_data(1, 512, data), num_writes: 0 };
        let scratch = vec![0u8; required_scratch_size(&mut blk_dev.blk).unwrap()];
        (blk_dev, scratch)
    }

    #[test]
    fn test_load_gpt_primary() {
        let disk = include_bytes!("../test/gpt_test.bin").to_vec();
        let (mut dev, mut scratch) = gpt_device(&disk);

        // Corrupt secondary.
        dev.blk.storage[disk.len() - 512..].copy_from_slice(vec![0u8; 512].as_slice());
        let mut gpt: Gpt = Default::default();
        dev.sync_gpt(&mut gpt, &mut scratch).unwrap();

        assert_eq!(gpt.entries().unwrap().len(), 2);
        gpt.find_partition("boot_a").unwrap().unwrap();
        gpt.find_partition("boot_b").unwrap().unwrap();
        assert!(gpt.find_partition("boot_c").unwrap().is_none());

        // Check that secondary is restored
        assert_eq!(dev.blk.storage, disk);
    }

    #[test]
    fn test_load_gpt_secondary() {
        let disk = include_bytes!("../test/gpt_test.bin").to_vec();
        let (mut dev, mut scratch) = gpt_device(&disk);

        // Corrupt primary.
        dev.blk.storage[512..1024].copy_from_slice(vec![0u8; 512].as_slice());
        let mut gpt: Gpt = Default::default();

        dev.sync_gpt(&mut gpt, &mut scratch).unwrap();
        assert_eq!(gpt.entries().unwrap().len(), 2);
        gpt.find_partition("boot_a").unwrap().unwrap();
        gpt.find_partition("boot_b").unwrap().unwrap();

        // Check that primary is restored
        assert_eq!(dev.blk.storage, disk);
    }

    #[test]
    fn test_good_gpt_no_repair_write() {
        let mut gpt: Gpt = Default::default();
        let disk = include_bytes!("../test/gpt_test.bin").to_vec();
        let (mut dev, mut scratch) = gpt_device(&disk);
        dev.sync_gpt(&mut gpt, &mut scratch).unwrap();
        assert_eq!(dev.num_writes, 0);
    }

    #[test]
    fn test_load_gpt_incorrect_magic() {
        let disk = include_bytes!("../test/gpt_test.bin").to_vec();
        let (mut dev, mut scratch) = gpt_device(&disk);
        let mut gpt: Gpt = Default::default();
        dev.sync_gpt(&mut gpt, &mut scratch).unwrap();

        as_gpt_header(&mut gpt.primary_header).magic = 0x123456;
        update_header_crc(&mut gpt.primary_header);
        dev.blk.storage[512..512 + gpt.primary_header.len()].clone_from_slice(&gpt.primary_header);

        dev.sync_gpt(&mut gpt, &mut scratch).unwrap();

        // Check that incorrect magic header is restored
        assert_eq!(dev.blk.storage, disk);
    }

    #[test]
    fn test_uninitialized_gpt() {
        let mut gpt: Gpt = Default::default();

        // Load a good GPT first.
        {
            let disk = include_bytes!("../test/gpt_test.bin").to_vec();
            let (mut dev, mut scratch) = gpt_device(&disk);
            dev.sync_gpt(&mut gpt, &mut scratch).unwrap();
        }

        // Load a bad GPT. Validate that the valid state is reset.
        {
            let (mut dev, mut scratch) = gpt_device(&vec![0u8; 64 * 1024]);
            assert!(dev.sync_gpt(&mut gpt, &mut scratch).is_err());
            assert!(gpt.entries().is_err());
            assert!(gpt.find_partition("").is_err());
        }
    }

    #[test]
    fn test_gpt_read() {
        let (mut dev, mut scratch) = gpt_device(include_bytes!("../test/gpt_test.bin"));
        let mut gpt: Gpt = Default::default();
        dev.sync_gpt(&mut gpt, &mut scratch).unwrap();

        let expect_boot_a = include_bytes!("../test/boot_a.bin");
        let expect_boot_b = include_bytes!("../test/boot_b.bin");

        let mut actual_boot_a = vec![0u8; expect_boot_a.len()];
        let mut actual_boot_b = vec![0u8; expect_boot_b.len()];

        dev.read_gpt(&gpt, "boot_a", 0, &mut actual_boot_a, &mut scratch).unwrap();
        assert_eq!(expect_boot_a.to_vec(), actual_boot_a);
        // partial read
        actual_boot_a = actual_boot_a[1..].to_vec();
        dev.read_gpt(&gpt, "boot_a", 1, &mut actual_boot_a, &mut scratch).unwrap();
        assert_eq!(expect_boot_a[1..].to_vec(), actual_boot_a);

        dev.read_gpt(&gpt, "boot_b", 0, &mut actual_boot_b, &mut scratch).unwrap();
        assert_eq!(expect_boot_b.to_vec(), actual_boot_b);
        // partial read
        actual_boot_b = actual_boot_b[1..].to_vec();
        dev.read_gpt(&gpt, "boot_b", 1, &mut actual_boot_b, &mut scratch).unwrap();
        assert_eq!(expect_boot_b[1..].to_vec(), actual_boot_b);
    }

    #[test]
    fn test_gpt_write() {
        let (mut dev, mut scratch) = gpt_device(include_bytes!("../test/gpt_test.bin"));
        let mut gpt: Gpt = Default::default();
        dev.sync_gpt(&mut gpt, &mut scratch).unwrap();

        let mut expect_boot_a = include_bytes!("../test/boot_a.bin").to_vec();
        expect_boot_a.reverse();
        let mut expect_boot_b = include_bytes!("../test/boot_b.bin").to_vec();
        expect_boot_b.reverse();

        let mut actual_boot_a = vec![0u8; expect_boot_a.len()];
        let mut actual_boot_b = vec![0u8; expect_boot_b.len()];

        // "boot_a" partition
        // Mutable version
        dev.write_gpt(&gpt, "boot_a", 0, &mut expect_boot_a[..], &mut scratch).unwrap();
        dev.read_gpt(&gpt, "boot_a", 0, &mut actual_boot_a, &mut scratch).unwrap();
        assert_eq!(expect_boot_a.to_vec(), actual_boot_a);
        // Mutable version, partial write.
        dev.write_gpt(&gpt, "boot_a", 1, &expect_boot_a[1..], &mut scratch).unwrap();
        dev.read_gpt(&gpt, "boot_a", 1, &mut actual_boot_a[1..], &mut scratch).unwrap();
        assert_eq!(expect_boot_a[1..], actual_boot_a[1..]);
        // Immutable version
        dev.write_gpt(&gpt, "boot_a", 0, &expect_boot_a[..] as &[u8], &mut scratch).unwrap();
        dev.read_gpt(&gpt, "boot_a", 0, &mut actual_boot_a, &mut scratch).unwrap();
        assert_eq!(expect_boot_a.to_vec(), actual_boot_a);
        // Immutable version, partial write.
        dev.write_gpt(&gpt, "boot_a", 1, &expect_boot_a[1..] as &[u8], &mut scratch).unwrap();
        dev.read_gpt(&gpt, "boot_a", 1, &mut actual_boot_a[1..], &mut scratch).unwrap();
        assert_eq!(expect_boot_a[1..], actual_boot_a[1..]);

        // "boot_b" partition
        // Mutable version
        dev.write_gpt(&gpt, "boot_b", 0, &mut expect_boot_b[..], &mut scratch).unwrap();
        dev.read_gpt(&gpt, "boot_b", 0, &mut actual_boot_b, &mut scratch).unwrap();
        assert_eq!(expect_boot_b.to_vec(), actual_boot_b);
        // Mutable version, partial write.
        dev.write_gpt(&gpt, "boot_b", 1, &expect_boot_b[1..], &mut scratch).unwrap();
        dev.read_gpt(&gpt, "boot_b", 1, &mut actual_boot_b[1..], &mut scratch).unwrap();
        assert_eq!(expect_boot_b[1..], actual_boot_b[1..]);
        // Immutable version
        dev.write_gpt(&gpt, "boot_b", 0, &expect_boot_b[..] as &[u8], &mut scratch).unwrap();
        dev.read_gpt(&gpt, "boot_b", 0, &mut actual_boot_b, &mut scratch).unwrap();
        assert_eq!(expect_boot_b.to_vec(), actual_boot_b);
        // Immutable version, partial write.
        dev.write_gpt(&gpt, "boot_b", 1, &expect_boot_b[1..] as &[u8], &mut scratch).unwrap();
        dev.read_gpt(&gpt, "boot_b", 1, &mut actual_boot_b[1..], &mut scratch).unwrap();
        assert_eq!(expect_boot_b[1..], actual_boot_b[1..]);
    }

    #[test]
    fn test_gpt_rw_overflow() {
        let (mut dev, mut scratch) = gpt_device(include_bytes!("../test/gpt_test.bin"));
        let mut gpt: Gpt = Default::default();
        dev.sync_gpt(&mut gpt, &mut scratch).unwrap();

        let mut boot_a = [0u8; include_bytes!("../test/boot_a.bin").len()];
        let mut boot_b = [0u8; include_bytes!("../test/boot_b.bin").len()];

        assert!(dev.read_gpt(&gpt, "boot_a", 1, &mut boot_a, &mut scratch).is_err());
        assert!(dev.write_gpt(&gpt, "boot_a", 1, &mut boot_a[..], &mut scratch).is_err());
        assert!(dev.write_gpt(&gpt, "boot_a", 1, &boot_a[..], &mut scratch).is_err());

        assert!(dev.read_gpt(&gpt, "boot_b", 1, &mut boot_b, &mut scratch).is_err());
        assert!(dev.write_gpt(&gpt, "boot_b", 1, &mut boot_b[..], &mut scratch).is_err());
        assert!(dev.write_gpt(&gpt, "boot_b", 1, &boot_b[..], &mut scratch).is_err());
    }
}
