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

use crate::{add, mul, round_up, sub, to_usize, BlockDevice, Result, StorageError, WriteBuffer};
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
    fn blocks(&self) -> Result<u64> {
        add(sub(self.last as u64, self.first as u64)?, 1)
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

const GPT_HEADER_SIZE: usize = core::mem::size_of::<GptHeader>(); // 92 bytes.
const GPT_HEADER_SIZE_PADDED: usize = 96; // 92 to 96 bytes.
const GPT_ENTRIES_SIZE: usize = core::mem::size_of::<GptEntry>() * 128;

/// An object that contains the GPT header/entries information.
///
/// Note that this is a ~34K size data structure. Use care when placing the structure on stack.
/// If your platform has limited stack space, use `Gpt::new_from_buffer()` to initilaize from an
/// externally provided buffer that is either heap allcoated or static.
#[repr(C)]
#[derive(Debug, Copy, Clone, AsBytes, FromBytes)]
pub struct Gpt {
    /// If the Gpt is valid or not. Cannot use bool, because it doesn't work with `LayoutVerified`.
    /// Use u64 type to force 8-bytes alignment for this structure. Can't specify via
    /// #[repr(C..)] because LayoutVerified only accepts non-align repr(C..).
    valid: u64,
    /// Number of valid GPT partition entries.
    num_valid_entries: u64,
    /// Raw bytes of primary GPT header.
    primary_header: [u8; GPT_HEADER_SIZE_PADDED],
    /// Raw bytes of primary GPT entries.
    primary_entries: [u8; GPT_ENTRIES_SIZE],
    /// Raw bytes of secondary GPT header.
    secondary_header: [u8; GPT_HEADER_SIZE_PADDED],
    /// Raw bytes of secondary GPT entries.
    secondary_entries: [u8; GPT_ENTRIES_SIZE],
}

impl Gpt {
    /// Create a Gpt instance from a provided buffer. The size of `buffer` must be at least
    /// that returned by `Gpt::required_buffer_size()`
    pub fn new_from_buffer(buffer: &mut [u8]) -> Result<&mut Gpt> {
        match buffer.len() >= Self::required_buffer_size() {
            true => {
                let addr_value = buffer.as_ptr() as u64;
                let aligned = sub(round_up(addr_value, 8)?, addr_value)?;
                let ret =
                    LayoutVerified::<_, Gpt>::new_from_prefix(&mut buffer[to_usize(aligned)?..])
                        .unwrap()
                        .0
                        .into_mut();
                ret.valid = 0;
                Ok(ret)
            }
            _ => Err(StorageError::InvalidInput),
        }
    }

    /// The minimum buffer size needed for `new_from_buffer()`
    pub const fn required_buffer_size() -> usize {
        // Add 7 more bytes to accommodate 8-byte alignment.
        core::mem::size_of::<Gpt>() + 7
    }

    /// Return the list of GPT entries.
    ///
    /// If the object does not contain a valid GPT, the method returns Error.
    pub fn entries(&self) -> Result<&[GptEntry]> {
        self.check_valid()?;
        Ok(&LayoutVerified::<_, [GptEntry]>::new_slice(&self.primary_entries[..])
            .unwrap()
            .into_slice()[..self.num_valid_entries as usize])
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
            1 => Ok(()),
            _ => Err(StorageError::InvalidInput),
        }
    }

    /// Load and sync GPT from a block device.
    fn load_and_sync(
        &mut self,
        blk_dev: &mut (impl BlockDevice + ?Sized),
        scratch: &mut [u8],
    ) -> Result<()> {
        self.valid = 0;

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
        let primary_header = &mut self.primary_header[..GPT_HEADER_SIZE];
        blk_dev.read(primary_header_pos, primary_header, scratch)?;
        blk_dev.read(primary_entries_pos, &mut self.primary_entries, scratch)?;
        // Load secondary
        let secondary_header = &mut self.secondary_header[..GPT_HEADER_SIZE];
        blk_dev.read(secondary_header_pos, secondary_header, scratch)?;
        blk_dev.read(secondary_entries_pos, &mut self.secondary_entries, scratch)?;

        if !validate_gpt(primary_header, &self.primary_entries) {
            if !validate_gpt(secondary_header, &self.secondary_entries) {
                return Err(StorageError::NoValidGpt);
            }

            // Restore to primary
            primary_header.clone_from_slice(secondary_header);
            self.primary_entries.clone_from_slice(&self.secondary_entries);
            as_gpt_header(primary_header).current = primary_header_blk as u64;
            as_gpt_header(primary_header).backup = secondary_header_blk as u64;
            as_gpt_header(primary_header).entries = primary_entries_blk as u64;
            update_header_crc(primary_header);
            blk_dev.write(primary_header_pos, primary_header, scratch)?;
            blk_dev.write(primary_entries_pos, &mut self.primary_entries[..], scratch)?;
        } else if !validate_gpt(secondary_header, &self.secondary_entries) {
            // Restore to secondary
            secondary_header.clone_from_slice(primary_header);
            self.secondary_entries.clone_from_slice(&self.primary_entries);
            as_gpt_header(secondary_header).current = secondary_header_blk as u64;
            as_gpt_header(secondary_header).backup = primary_header_blk as u64;
            as_gpt_header(secondary_header).entries = secondary_entries_blk as u64;
            update_header_crc(secondary_header);
            blk_dev.write(secondary_header_pos, secondary_header, scratch)?;
            blk_dev.write(secondary_entries_pos, &mut self.secondary_entries[..], scratch)?;
        }
        self.valid = 1;
        // Calculate actual number of GPT entries by finding the first invalid entry.
        let entries = LayoutVerified::<_, [GptEntry]>::new_slice(&self.primary_entries[..])
            .unwrap()
            .into_slice();
        self.num_valid_entries = match entries.iter().position(|e| e.is_null()) {
            Some(idx) => idx as u64,
            _ => self.entries()?.len() as u64,
        };
        Ok(())
    }
}

/// Wrapper of gpt.load_and_sync(). Library internal helper for BlockDevice::sync_gpt().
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
    offset: u64,
    len: u64,
) -> Result<u64> {
    match add(offset, len)? <= mul(entry.blocks()?, blk_dev.block_size())? {
        true => Ok(add(mul(entry.first, blk_dev.block_size())?, offset)?),
        false => Err(StorageError::OutOfRange),
    }
}

/// Read GPT partition. Library internal helper for BlockDevice::read_gpt().
pub fn read_gpt(
    blk_dev: &mut (impl BlockDevice + ?Sized),
    gpt: &Gpt,
    part_name: &str,
    offset: u64,
    out: &mut [u8],
    scratch: &mut [u8],
) -> Result<()> {
    match gpt.find_partition(part_name) {
        Ok(Some(e)) => {
            let abs_offset = check_offset(blk_dev, e, offset, out.len() as u64)?;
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
    offset: u64,
    mut data: B,
    scratch: &mut [u8],
) -> Result<()>
where
    B: WriteBuffer,
{
    match gpt.find_partition(part_name) {
        Ok(Some(e)) => {
            let abs_offset = check_offset(blk_dev, e, offset, data.data_len()? as u64)?;
            blk_dev.write(abs_offset, data, scratch)
        }
        _ => Err(StorageError::NotExist),
    }
}

impl Default for Gpt {
    fn default() -> Self {
        Self {
            valid: 0,
            num_valid_entries: 0,
            primary_header: [0u8; GPT_HEADER_SIZE_PADDED],
            primary_entries: [0u8; GPT_ENTRIES_SIZE],
            secondary_header: [0u8; GPT_HEADER_SIZE_PADDED],
            secondary_entries: [0u8; GPT_ENTRIES_SIZE],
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
        fn block_size(&mut self) -> u64 {
            self.blk.block_size()
        }

        fn num_blocks(&mut self) -> u64 {
            self.blk.num_blocks()
        }

        fn alignment(&mut self) -> u64 {
            self.blk.alignment()
        }

        fn read_blocks(&mut self, blk_offset: u64, out: &mut [u8]) -> bool {
            self.blk.read_blocks(blk_offset, out)
        }

        fn write_blocks(&mut self, blk_offset: u64, data: &[u8]) -> bool {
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
    fn test_new_from_buffer() {
        let disk = include_bytes!("../test/gpt_test.bin").to_vec();
        let (mut dev, mut scratch) = gpt_device(&disk);

        let mut buffer = vec![0u8; Gpt::required_buffer_size()];
        let gpt = Gpt::new_from_buffer(&mut buffer[..]).unwrap();
        dev.sync_gpt(gpt, &mut scratch).unwrap();

        assert_eq!(gpt.entries().unwrap().len(), 2);
        gpt.find_partition("boot_a").unwrap().unwrap();
        gpt.find_partition("boot_b").unwrap().unwrap();
        assert!(gpt.find_partition("boot_c").unwrap().is_none());
    }

    #[test]
    fn test_new_from_buffer_too_small() {
        let mut buffer = vec![0u8; Gpt::required_buffer_size() - 1];
        assert!(Gpt::new_from_buffer(&mut buffer[..]).is_err());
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

        let primary_header = &mut gpt.primary_header[..GPT_HEADER_SIZE];
        as_gpt_header(primary_header).magic = 0x123456;
        update_header_crc(primary_header);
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
