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

use crate::{add, mul, sub, GblBlockDevice, GblBlockDeviceIo, Result};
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

#[repr(C)]
#[derive(Debug, Copy, Clone, FromBytes, AsBytes)]
pub struct GptEntry {
    pub type_: [u8; GPT_GUID_LEN],
    pub guid: [u8; GPT_GUID_LEN],
    pub first: u64,
    pub last: u64,
    pub flags: u64,
    pub name: [u16; 36],
}

impl GptEntry {
    fn size_blocks(&self) -> Result<usize> {
        add(sub(self.last as usize, self.first as usize)?, 1)
    }
}

// Raise to 8-byte alignment so that GptEntry can be safely parsed from `entries`
#[repr(C, align(8))]
#[derive(Debug, Copy, Clone)]
pub struct Gpt {
    header: [u8; core::mem::size_of::<GptHeader>()],
    entries: [u8; core::mem::size_of::<GptEntry>() * 128],
}

impl core::default::Default for Gpt {
    fn default() -> Self {
        Self {
            header: [0u8; core::mem::size_of::<GptHeader>()],
            entries: [0u8; core::mem::size_of::<GptEntry>() * 128],
        }
    }
}

impl Gpt {
    fn load<T: GblBlockDevice>(&mut self, gbl_blk_dev: &mut GblBlockDeviceIo<T>) -> Result<()> {
        let block_size = gbl_blk_dev.blk_dev.block_size();
        if block_size != 512 && block_size != 4096 {
            return Err("Native block size oesn't look like a GPT");
        }
        // Load primary first
        gbl_blk_dev.read(block_size, &mut self.header)?;
        gbl_blk_dev.read(2 * block_size, &mut self.entries)?;
        if !self.validate_crc() {
            // Load secondary
            let total_blocks = gbl_blk_dev.blk_dev.num_blocks();
            gbl_blk_dev.read(mul(sub(total_blocks, 1)?, block_size)?, &mut self.header)?;
            gbl_blk_dev.read(mul(sub(total_blocks, 33)?, block_size)?, &mut self.entries)?;
            if !self.validate_crc() {
                return Err("No valid GPT header");
            }
            // TODO(): Restore to primary
        } else {
            // TODO(): Restore to secondary
        }

        Ok(())
    }

    fn header(&mut self) -> LayoutVerified<&mut [u8], GptHeader> {
        // We don't expect this to fail in anycase.
        LayoutVerified::<_, GptHeader>::new(&mut self.header[..]).unwrap()
    }

    fn entries(&mut self) -> LayoutVerified<&mut [u8], [GptEntry]> {
        // We don't expect this to fail in anycase.
        LayoutVerified::<_, [GptEntry]>::new_slice(&mut self.entries[..]).unwrap()
    }

    fn find_partition(&mut self, part: &str) -> core::option::Option<&GptEntry> {
        for entry in self.entries().into_slice() {
            // simplified utf16 string matching
            if part.len() > entry.name.len()
                || entry.name[part.len()] != 0
                || !part.chars().zip(entry.name.iter()).all(|(lhs, rhs)| lhs as u16 == *rhs)
            {
                continue;
            }
            return Some(entry);
        }
        None
    }

    fn validate_crc(&mut self) -> bool {
        let crc32_expected = self.header().crc32;
        self.header().crc32 = 0;
        let crc32_actual = crc32(&self.header);
        self.header().crc32 = crc32_expected;
        crc32_actual == crc32_expected && self.header().entries_crc == crc32(&self.entries)
    }
}

/// Parse and sync GPT header from a block device.
///
/// * The API validates and restores primary/secondary GPT header.
///
/// * `gbl_blk_dev`: An instance of `GblBlockDeviceIo`.
///
/// * `gpt`: An instance of Gpt
pub fn gpt_sync<T: GblBlockDevice>(
    gbl_blk_dev: &mut GblBlockDeviceIo<T>,
    gpt: &mut Gpt,
) -> Result<()> {
    gpt.load(gbl_blk_dev)
}

/// Read from a GPT partition of a block device.
///
/// * `gbl_blk_dev`: An instance of `GblBlockDeviceIo`.
///
/// * `offset`: Offset in number of bytes to read from the partition.
///
/// * `out`: Buffer to store the read data.
///
/// * Returns success when exactly `out.len()` of bytes are read sucessfully.
pub fn gpt_read<T: GblBlockDevice>(
    gbl_blk_dev: &mut GblBlockDeviceIo<T>,
    gpt: &mut Gpt,
    part_name: &str,
    offset: usize,
    out: &mut [u8],
) -> Result<()> {
    match gpt.find_partition(part_name) {
        Some(e) => {
            if offset >= mul(e.size_blocks()?, gbl_blk_dev.blk_dev.block_size())? {
                return Err("partition read overflow");
            }
            let part_offset = mul(e.first as usize, gbl_blk_dev.blk_dev.block_size())?;
            gbl_blk_dev.read(add(part_offset, offset)?, out)
        }
        _ => Err("partition not found"),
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

    use crate::test::TestBlockDevice;

    #[test]
    fn test_gpt() {
        let test_gpt = include_bytes!("../test/gpt.bin");
        let mut test_blk_dev = TestBlockDevice::new_with_data(64, 512, test_gpt);
        let mut scratch =
            vec![0u8; GblBlockDeviceIo::required_scratch_size(&mut test_blk_dev).unwrap()];
        let mut gbl_blk_dev = GblBlockDeviceIo::new(&mut test_blk_dev, &mut scratch).unwrap();
        let mut gpt: Gpt = Default::default();
        gpt_sync(&mut gbl_blk_dev, &mut gpt).unwrap();
    }
}
