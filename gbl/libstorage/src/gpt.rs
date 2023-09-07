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

use crate::{add, mul, read, sub, write, BlockDevice, Result, StorageError, WriteBuffer};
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
        // partition name: "abc", [first, last]: [123, 456]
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

/// An object that hosts the GPT information parsed from `gpt_sync()`.
///
/// Note that this is a ~17K size data structure. Use care when placing the structure on stack.
#[derive(Debug, Copy, Clone)]
pub struct Gpt {
    /// If the Gpt contains valid information or not.
    valid: bool,
    /// Number of valid GPT partition entries.
    num_valid_entries: usize,
    /// Raw bytes of GPT header.
    header: [u8; core::mem::size_of::<GptHeader>()],
    /// Raw bytes of GPT entries.
    entries: GptEntries,
}

impl Gpt {
    /// Returns the list of GPT entries.
    ///
    /// If the object does not contain a valid GPT, the method returns Error.
    pub fn entries(&self) -> Result<&[GptEntry]> {
        self.check_valid()?;
        Ok(
            &LayoutVerified::<_, [GptEntry]>::new_slice(&self.entries.raw[..])
                .unwrap()
                .into_slice()[..self.num_valid_entries],
        )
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
                || !part
                    .chars()
                    .zip(entry.name.iter())
                    .all(|(lhs, rhs)| lhs as u16 == *rhs)
            {
                continue;
            }
            return Ok(Some(entry));
        }
        Ok(None)
    }

    /// Get a reference to the GptHeader from bytes.
    fn header(&mut self) -> &mut GptHeader {
        LayoutVerified::<_, GptHeader>::new(&mut self.header[..])
            .unwrap()
            .into_mut()
    }

    /// Validate header and entries crc32.
    fn validate_crc(&mut self) -> bool {
        if self.header().magic != 0x5452415020494645 {
            return false;
        }
        let crc32_expected = self.header().crc32;
        self.header().crc32 = 0;
        let crc32_actual = crc32(&self.header);
        self.header().crc32 = crc32_expected;
        crc32_actual == crc32_expected && self.header().entries_crc == crc32(&self.entries.raw)
    }

    /// Update header crc32
    fn update_crc(&mut self) {
        self.header().crc32 = 0;
        self.header().crc32 = crc32(&self.header);
    }

    /// Check whether the Gpt has been initialized.
    fn check_valid(&self) -> Result<()> {
        match self.valid {
            true => Ok(()),
            false => Err(StorageError::InvalidInput),
        }
    }

    /// Load/restore GPT from a block device.
    fn load_and_sync(&mut self, blk_dev: &mut impl BlockDevice, scratch: &mut [u8]) -> Result<()> {
        let block_size = blk_dev.block_size();
        let total_blocks = blk_dev.num_blocks();

        let primary_header_blk = 1;
        let primary_header = block_size;
        let primary_entries_blk = 2;
        let primary_entries = mul(primary_entries_blk, block_size)?;

        let secondary_header_blk = sub(total_blocks, 1)?;
        let secondary_header = mul(secondary_header_blk, block_size)?;
        let secondary_entries_blk = sub(total_blocks, 33)?;
        let secondary_entries = mul(secondary_entries_blk, block_size)?;

        // Load primary first
        read(blk_dev, primary_header, &mut self.header, scratch)?;
        read(blk_dev, primary_entries, &mut self.entries.raw, scratch)?;
        if !self.validate_crc() {
            // Load secondary
            read(blk_dev, secondary_header, &mut self.header, scratch)?;
            read(blk_dev, secondary_entries, &mut self.entries.raw, scratch)?;
            if !self.validate_crc() {
                return Err(StorageError::NoValidGpt);
            }
            // Restore to primary
            self.header().current = primary_header_blk as u64;
            self.header().backup = secondary_header_blk as u64;
            self.header().entries = primary_entries_blk as u64;
            self.update_crc();
            write(blk_dev, primary_header, &mut self.header[..], scratch)?;
            write(blk_dev, primary_entries, &mut self.entries.raw[..], scratch)?;
        } else {
            // Restore to secondary
            self.header().current = secondary_header_blk as u64;
            self.header().backup = primary_header_blk as u64;
            self.header().entries = secondary_entries_blk as u64;
            self.update_crc();
            write(blk_dev, secondary_header, &mut self.header[..], scratch)?;
            write(
                blk_dev,
                secondary_entries,
                &mut self.entries.raw[..],
                scratch,
            )?;
        }
        self.valid = true;
        // Calculate actual number of GPT entries by finding the first invalid entry.
        let entries = LayoutVerified::<_, [GptEntry]>::new_slice(&self.entries.raw[..])
            .unwrap()
            .into_slice();
        self.num_valid_entries = match entries.iter().position(|e| e.is_null()) {
            Some(idx) => idx,
            _ => self.entries()?.len(),
        };
        Ok(())
    }
}

impl Default for Gpt {
    fn default() -> Self {
        Self {
            valid: false,
            num_valid_entries: 0,
            header: [0u8; core::mem::size_of::<GptHeader>()],
            entries: GptEntries {
                raw: [0u8; core::mem::size_of::<GptEntry>() * 128],
            },
        }
    }
}

/// Parse and sync GPT from a block device.
///
/// * The API validates and restores primary/secondary GPT header.
///
/// * `gpt`: An output instance of Gpt for storing the parsed GPT info.
///
/// * `scratch`: A scratch buffer for reading/writing `blk_dev`. Must have a size at least
///   `required_scratch_size(blk_dev)`. See `gbl_storage::read()/write()` for more details.
pub fn gpt_sync(blk_dev: &mut impl BlockDevice, gpt: &mut Gpt, scratch: &mut [u8]) -> Result<()> {
    gpt.load_and_sync(blk_dev, scratch)
}

/// Read a GPT partition on a block device
///
/// # Args
///
/// * `gpt`: An instance of Gpt parsed from `blk_dev` via `gpt_sync()`.
///
/// * `part_name`: Name of the partition.
///
/// * `offset`: Offset in number of bytes into the partition.
///
/// * `out`: Buffer to store the read data.
///
/// * `scratch`: A scratch buffer for reading/writing `blk_dev`. Must have a size at least
///   `required_scratch_size(blk_dev)`. See `gbl_storage::read()/write()` for more details.
///
/// # Returns
///
/// Returns success when exactly `out.len()` of bytes are read successfully.
pub fn gpt_read(
    blk_dev: &mut impl BlockDevice,
    gpt: &Gpt,
    part_name: &str,
    offset: usize,
    out: &mut [u8],
    scratch: &mut [u8],
) -> Result<()> {
    match gpt.find_partition(part_name) {
        Ok(Some(e)) => match add(offset, out.len())? <= mul(e.blocks()?, blk_dev.block_size())? {
            true => {
                let part_offset = mul(e.first as usize, blk_dev.block_size())?;
                read(blk_dev, add(part_offset, offset)?, out, scratch)
            }
            false => Err(StorageError::OutOfRange),
        },
        _ => Err(StorageError::NotExist),
    }
}

/// Write a GPT partition on a block device
///
/// # Args
///
/// * `gpt`: An instance of Gpt parsed from `blk_dev` via `gpt_sync()`.
///
/// * `part_name`: Name of the partition.
///
/// * `offset`: Offset in number of bytes
///
/// * `data`: Data to write. See `data` passed to `gbl_storage::write()` for details.
///
/// * `scratch`: A scratch buffer for reading/writing `blk_dev`. Must have a size at least
///   `required_scratch_size(blk_dev)`. See `gbl_storage::read()/write()` for more details.
///
/// # Returns
///
/// Returns success when exactly `data.len()` of bytes are written successfully.
pub fn gpt_write<B>(
    blk_dev: &mut impl BlockDevice,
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
            match add(offset, data.data_len()?)? <= mul(e.blocks()?, blk_dev.block_size())? {
                true => {
                    let part_offset = mul(e.first as usize, blk_dev.block_size())?;
                    write(blk_dev, add(part_offset, offset)?, data, scratch)
                }
                false => Err(StorageError::OutOfRange),
            }
        }
        _ => Err(StorageError::NotExist),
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

    fn gpt_device(data: &[u8]) -> (TestBlockDevice, Vec<u8>) {
        let mut blk_dev = TestBlockDevice::new_with_data(1, 512, data);
        let scratch = vec![0u8; required_scratch_size(&mut blk_dev).unwrap()];
        (blk_dev, scratch)
    }

    #[test]
    fn test_load_gpt_primary() {
        let disk = include_bytes!("../test/gpt_test.bin").to_vec();
        let (mut dev, mut scratch) = gpt_device(&disk);

        // Corrupt secondary.
        dev.storage[disk.len() - 512..].copy_from_slice(vec![0u8; 512].as_slice());
        let mut gpt: Gpt = Default::default();
        gpt_sync(&mut dev, &mut gpt, &mut scratch).unwrap();

        assert_eq!(gpt.entries().unwrap().len(), 2);
        gpt.find_partition("boot_a").unwrap().unwrap();
        gpt.find_partition("boot_b").unwrap().unwrap();
        assert!(gpt.find_partition("boot_c").unwrap().is_none());

        // Check that secondary is restored
        assert_eq!(dev.storage, disk);
    }

    #[test]
    fn test_load_gpt_secondary() {
        let disk = include_bytes!("../test/gpt_test.bin").to_vec();
        let (mut dev, mut scratch) = gpt_device(&disk);

        // Corrupt primary.
        dev.storage[512..1024].copy_from_slice(vec![0u8; 512].as_slice());
        let mut gpt: Gpt = Default::default();

        gpt_sync(&mut dev, &mut gpt, &mut scratch).unwrap();
        assert_eq!(gpt.entries().unwrap().len(), 2);
        gpt.find_partition("boot_a").unwrap().unwrap();
        gpt.find_partition("boot_b").unwrap().unwrap();

        // Check that primary is restored
        assert_eq!(dev.storage, disk);
    }

    #[test]
    fn test_load_gpt_incorrect_magic() {
        let disk = include_bytes!("../test/gpt_test.bin").to_vec();
        let (mut dev, mut scratch) = gpt_device(&disk);
        let mut gpt: Gpt = Default::default();
        gpt_sync(&mut dev, &mut gpt, &mut scratch).unwrap();

        gpt.header().magic = 0x123456;
        gpt.update_crc();
        dev.storage[512..512 + gpt.header.len()].clone_from_slice(&gpt.header);

        gpt_sync(&mut dev, &mut gpt, &mut scratch).unwrap();

        // Check that incorrect magic header is restored
        assert_eq!(dev.storage, disk);
    }

    #[test]
    fn test_uninitialized_gpt() {
        let (mut dev, mut scratch) = gpt_device(&vec![0u8; 64 * 1024]);
        let mut gpt: Gpt = Default::default();
        assert!(gpt_sync(&mut dev, &mut gpt, &mut scratch).is_err());
        assert!(gpt.entries().is_err());
        assert!(gpt.find_partition("").is_err());
    }

    #[test]
    fn test_gpt_read() {
        let (mut dev, mut scratch) = gpt_device(include_bytes!("../test/gpt_test.bin"));
        let mut gpt: Gpt = Default::default();
        gpt_sync(&mut dev, &mut gpt, &mut scratch).unwrap();

        let expect_boot_a = include_bytes!("../test/boot_a.bin");
        let expect_boot_b = include_bytes!("../test/boot_b.bin");

        let mut actual_boot_a = vec![0u8; expect_boot_a.len()];
        let mut actual_boot_b = vec![0u8; expect_boot_b.len()];

        gpt_read(
            &mut dev,
            &gpt,
            "boot_a",
            0,
            &mut actual_boot_a,
            &mut scratch,
        )
        .unwrap();
        assert_eq!(expect_boot_a.to_vec(), actual_boot_a);
        // partial read
        actual_boot_a = actual_boot_a[1..].to_vec();
        gpt_read(
            &mut dev,
            &gpt,
            "boot_a",
            1,
            &mut actual_boot_a,
            &mut scratch,
        )
        .unwrap();
        assert_eq!(expect_boot_a[1..].to_vec(), actual_boot_a);

        gpt_read(
            &mut dev,
            &gpt,
            "boot_b",
            0,
            &mut actual_boot_b,
            &mut scratch,
        )
        .unwrap();
        assert_eq!(expect_boot_b.to_vec(), actual_boot_b);
        // partial read
        actual_boot_b = actual_boot_b[1..].to_vec();
        gpt_read(
            &mut dev,
            &gpt,
            "boot_b",
            1,
            &mut actual_boot_b,
            &mut scratch,
        )
        .unwrap();
        assert_eq!(expect_boot_b[1..].to_vec(), actual_boot_b);
    }

    #[test]
    fn test_gpt_write() {
        let (mut dev, mut scratch) = gpt_device(include_bytes!("../test/gpt_test.bin"));
        let mut gpt: Gpt = Default::default();
        gpt_sync(&mut dev, &mut gpt, &mut scratch).unwrap();

        let mut expect_boot_a = include_bytes!("../test/boot_a.bin").to_vec();
        expect_boot_a.reverse();
        let mut expect_boot_b = include_bytes!("../test/boot_b.bin").to_vec();
        expect_boot_b.reverse();

        let mut actual_boot_a = vec![0u8; expect_boot_a.len()];
        let mut actual_boot_b = vec![0u8; expect_boot_b.len()];

        // "boot_a" partition
        // Mutable version
        gpt_write(
            &mut dev,
            &gpt,
            "boot_a",
            0,
            &mut expect_boot_a[..],
            &mut scratch,
        )
        .unwrap();
        gpt_read(
            &mut dev,
            &gpt,
            "boot_a",
            0,
            &mut actual_boot_a,
            &mut scratch,
        )
        .unwrap();
        assert_eq!(expect_boot_a.to_vec(), actual_boot_a);
        // Mutable version, partial write.
        gpt_write(
            &mut dev,
            &gpt,
            "boot_a",
            1,
            &expect_boot_a[1..],
            &mut scratch,
        )
        .unwrap();
        gpt_read(
            &mut dev,
            &gpt,
            "boot_a",
            1,
            &mut actual_boot_a[1..],
            &mut scratch,
        )
        .unwrap();
        assert_eq!(expect_boot_a[1..], actual_boot_a[1..]);
        // Immutable version
        gpt_write(
            &mut dev,
            &gpt,
            "boot_a",
            0,
            &expect_boot_a[..] as &[u8],
            &mut scratch,
        )
        .unwrap();
        gpt_read(
            &mut dev,
            &gpt,
            "boot_a",
            0,
            &mut actual_boot_a,
            &mut scratch,
        )
        .unwrap();
        assert_eq!(expect_boot_a.to_vec(), actual_boot_a);
        // Immutable version, partial write.
        gpt_write(
            &mut dev,
            &gpt,
            "boot_a",
            1,
            &expect_boot_a[1..] as &[u8],
            &mut scratch,
        )
        .unwrap();
        gpt_read(
            &mut dev,
            &gpt,
            "boot_a",
            1,
            &mut actual_boot_a[1..],
            &mut scratch,
        )
        .unwrap();
        assert_eq!(expect_boot_a[1..], actual_boot_a[1..]);

        // "boot_b" partition
        // Mutable version
        gpt_write(
            &mut dev,
            &gpt,
            "boot_b",
            0,
            &mut expect_boot_b[..],
            &mut scratch,
        )
        .unwrap();
        gpt_read(
            &mut dev,
            &gpt,
            "boot_b",
            0,
            &mut actual_boot_b,
            &mut scratch,
        )
        .unwrap();
        assert_eq!(expect_boot_b.to_vec(), actual_boot_b);
        // Mutable version, partial write.
        gpt_write(
            &mut dev,
            &gpt,
            "boot_b",
            1,
            &expect_boot_b[1..],
            &mut scratch,
        )
        .unwrap();
        gpt_read(
            &mut dev,
            &gpt,
            "boot_b",
            1,
            &mut actual_boot_b[1..],
            &mut scratch,
        )
        .unwrap();
        assert_eq!(expect_boot_b[1..], actual_boot_b[1..]);
        // Immutable version
        gpt_write(
            &mut dev,
            &gpt,
            "boot_b",
            0,
            &expect_boot_b[..] as &[u8],
            &mut scratch,
        )
        .unwrap();
        gpt_read(
            &mut dev,
            &gpt,
            "boot_b",
            0,
            &mut actual_boot_b,
            &mut scratch,
        )
        .unwrap();
        assert_eq!(expect_boot_b.to_vec(), actual_boot_b);
        // Immutable version, partial write.
        gpt_write(
            &mut dev,
            &gpt,
            "boot_b",
            1,
            &expect_boot_b[1..] as &[u8],
            &mut scratch,
        )
        .unwrap();
        gpt_read(
            &mut dev,
            &gpt,
            "boot_b",
            1,
            &mut actual_boot_b[1..],
            &mut scratch,
        )
        .unwrap();
        assert_eq!(expect_boot_b[1..], actual_boot_b[1..]);
    }

    #[test]
    fn test_gpt_rw_overflow() {
        let (mut dev, mut scratch) = gpt_device(include_bytes!("../test/gpt_test.bin"));
        let mut gpt: Gpt = Default::default();
        gpt_sync(&mut dev, &mut gpt, &mut scratch).unwrap();

        let mut boot_a = [0u8; include_bytes!("../test/boot_a.bin").len()];
        let mut boot_b = [0u8; include_bytes!("../test/boot_b.bin").len()];

        assert!(gpt_read(&mut dev, &gpt, "boot_a", 1, &mut boot_a, &mut scratch).is_err());
        assert!(gpt_write(&mut dev, &gpt, "boot_a", 1, &mut boot_a[..], &mut scratch).is_err());
        assert!(gpt_write(&mut dev, &gpt, "boot_a", 1, &boot_a[..], &mut scratch).is_err());

        assert!(gpt_read(&mut dev, &gpt, "boot_b", 1, &mut boot_b, &mut scratch).is_err());
        assert!(gpt_write(&mut dev, &gpt, "boot_b", 1, &mut boot_b[..], &mut scratch).is_err());
        assert!(gpt_write(&mut dev, &gpt, "boot_b", 1, &boot_b[..], &mut scratch).is_err());
    }
}
