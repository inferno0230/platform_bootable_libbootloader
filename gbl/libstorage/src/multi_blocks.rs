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

use crate::{mul, AsBlockDevice, GptEntry, Result, StorageError};

/// `AsMultiBlockDevices` provides APIs for finding/reading/writing raw data or GPT partitions from
/// multiple block devices.
pub trait AsMultiBlockDevices {
    /// Calls closure `f` for each `AsBlockDevice` object and its unique `id` until reaching end or
    /// `f` returns true.
    fn for_each_until(&mut self, f: &mut dyn FnMut(&mut dyn AsBlockDevice, u64) -> bool);

    /// Reads a block device.
    fn read(&mut self, id: u64, offset: u64, out: &mut [u8]) -> Result<()> {
        with_id(self, id, |dev| dev.read(offset, out))?
    }

    /// Writes a block device with a mutable input buffer.
    fn write_mut(&mut self, id: u64, offset: u64, data: &mut [u8]) -> Result<()> {
        with_id(self, id, |dev| dev.write_mut(offset, &mut data[..]))?
    }

    /// Writes a block device with a const input buffer.
    fn write(&mut self, id: u64, offset: u64, data: &[u8]) -> Result<()> {
        with_id(self, id, |dev| dev.write(offset, &data[..]))?
    }

    /// Syncs gpt for a block device
    fn sync_gpt(&mut self, id: u64) -> Result<()> {
        with_id(self, id, |dev| dev.sync_gpt().map(|_| ()))?
    }

    /// Syncs gpt for all block devices. Caller provides a callback for handling sync error for
    /// each block device.
    fn sync_gpt_all(&mut self, f: &mut dyn FnMut(&mut dyn AsBlockDevice, u64, StorageError)) {
        self.for_each_until(&mut |v, id| {
            match v.sync_gpt() {
                Err(e) => f(v, id, e),
                _ => {}
            }
            false
        });
    }

    /// Checks that a partition exists and is unique among all block devices with GPT.
    fn check_part(&mut self, part: &str) -> Result<()> {
        let mut count = 0usize;
        self.for_each_until(&mut |v, _| {
            count += (|| -> Result<bool> { Ok(v.gpt()?.find_partition(part)?.is_some()) })()
                .unwrap_or(false) as usize;
            count > 1
        });
        match count {
            1 => Ok(()),
            0 => Err(StorageError::NotExist),
            _ => Err(StorageError::PartitionNotUnique),
        }
    }

    /// Returns the block size and `GptEntry` for a partition from the block device of the given
    /// `id`. If `id` is None, the method checks that partition is unique before proceeding.
    fn find_partition(&mut self, id: Option<u64>, part: &str) -> Result<(u64, GptEntry)> {
        let get = |dev: &mut dyn AsBlockDevice| match dev.gpt()?.find_partition(part)?.map(|v| *v) {
            Some(p) => Ok((dev.block_io().block_size(), p)),
            _ => Err(StorageError::NotExist),
        };
        match id {
            Some(id) => with_id(self, id, |dev| get(dev))?,
            _ => {
                self.check_part(part)?;
                until_ok(self, |dev, _| get(dev))
            }
        }
    }

    /// Returns the size of a partition for the block device of the given `id`. If
    /// `id` is None, the method checks that partition is unique before proceeding.
    fn partition_size(&mut self, id: Option<u64>, part: &str) -> Result<u64> {
        let (block_size, entry) = self.find_partition(id, part)?;
        Ok(mul(block_size, entry.blocks()?)?)
    }

    /// Reads a GPT partition from the block device of the given id. If `id` is NONE, the method
    /// checks that partition is unique before proceeding.
    fn read_gpt_partition(
        &mut self,
        id: Option<u64>,
        part_name: &str,
        offset: u64,
        out: &mut [u8],
    ) -> Result<()> {
        match id {
            Some(id) => with_id(self, id, |dev| dev.read_gpt_partition(part_name, offset, out))?,
            _ => {
                self.check_part(part_name)?;
                until_ok(self, |dev, _| dev.read_gpt_partition(part_name, offset, out))
            }
        }
    }

    /// Writes a GPT partition on the block device of the given id with mutable input buffer. If
    /// `id` is NONE, the method checks that partition is unique before proceeding.
    fn write_gpt_partition_mut(
        &mut self,
        id: Option<u64>,
        part_name: &str,
        offset: u64,
        data: &mut [u8],
    ) -> Result<()> {
        match id {
            Some(id) => with_id(self, id, |dev| {
                dev.write_gpt_partition_mut(part_name, offset, &mut data[..])
            })?,
            _ => {
                self.check_part(part_name)?;
                until_ok(self, |dev, _| {
                    dev.write_gpt_partition_mut(part_name, offset, &mut data[..])
                })
            }
        }
    }

    /// Writes a GPT partition on the block device of the given id with const input buffer. If
    /// `id` is NONE, the method checks that partition is unique before proceeding.
    fn write_gpt_partition(
        &mut self,
        id: Option<u64>,
        part_name: &str,
        offset: u64,
        data: &mut [u8],
    ) -> Result<()> {
        match id {
            Some(id) => {
                with_id(self, id, |dev| dev.write_gpt_partition(part_name, offset, &mut data[..]))?
            }
            _ => {
                self.check_part(part_name)?;
                until_ok(self, |dev, _| dev.write_gpt_partition(part_name, offset, &mut data[..]))
            }
        }
    }
}

/// Iterates and runs a closure on each block device until `Ok(R)` is returned.
fn until_ok<F, R>(devs: &mut (impl AsMultiBlockDevices + ?Sized), mut f: F) -> Result<R>
where
    F: FnMut(&mut dyn AsBlockDevice, u64) -> Result<R>,
{
    let mut res: Result<R> = Err(StorageError::BlockDeviceNotFound);
    devs.for_each_until(&mut |v, id| {
        res = f(v, id);
        res.is_ok()
    });
    res
}

/// Finds the first block device with the given ID and runs a closure with it.
pub fn with_id<F, R>(
    devs: &mut (impl AsMultiBlockDevices + ?Sized),
    dev_id: u64,
    mut f: F,
) -> Result<R>
where
    F: FnMut(&mut dyn AsBlockDevice) -> R,
{
    until_ok(devs, |dev, id| match dev_id == id {
        true => Ok(f(dev)),
        _ => Err(StorageError::BlockDeviceNotFound),
    })
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::gpt::test::gpt_block_device;
    use crate::test::TestBlockDevice;
    use crate::AsMultiBlockDevices;

    impl<B: AsBlockDevice> AsMultiBlockDevices for Vec<B> {
        fn for_each_until(&mut self, f: &mut dyn FnMut(&mut dyn AsBlockDevice, u64) -> bool) {
            for (idx, ele) in self.iter_mut().enumerate() {
                if f(ele, u64::try_from(idx).unwrap()) {
                    return;
                }
            }
        }
    }

    #[test]
    fn test_multi_block_read() {
        let off = 512; // Randomly selected offset.
        let blk_0 = include_bytes!("../test/gpt_test_1.bin");
        let blk_1 = include_bytes!("../test/gpt_test_2.bin");
        let mut devs = vec![gpt_block_device(128, blk_0), gpt_block_device(128, blk_1)];

        let mut out = vec![0u8; blk_0[off..].len()];
        devs.read(0, u64::try_from(off).unwrap(), &mut out[..]).unwrap();
        assert_eq!(out, blk_0[off..]);

        let mut out = vec![0u8; blk_1[off..].len()];
        devs.read(1, u64::try_from(off).unwrap(), &mut out[..]).unwrap();
        assert_eq!(out, blk_1[off..]);

        assert!(devs.read(2, 0, &mut out[..]).is_err());
    }

    #[test]
    fn test_multi_block_write() {
        let off = 512; // Randomly selected offset.
        let mut blk_0 = Vec::from(include_bytes!("../test/gpt_test_1.bin"));
        let mut blk_1 = Vec::from(include_bytes!("../test/gpt_test_2.bin"));
        let mut devs = vec![
            gpt_block_device(128, &vec![0u8; blk_0.len()][..]),
            gpt_block_device(128, &vec![0u8; blk_1.len()][..]),
        ];

        devs.write(0, u64::try_from(off).unwrap(), &mut blk_0[off..]).unwrap();
        assert_eq!(blk_0[off..], devs[0].io.storage[off..]);

        devs.write(1, u64::try_from(off).unwrap(), &mut blk_1[off..]).unwrap();
        assert_eq!(blk_1[off..], devs[1].io.storage[off..]);

        assert!(devs.write_mut(2, 0, &mut []).is_err());
    }

    #[test]
    fn test_multi_block_gpt_partition_size() {
        let devs = &mut vec![
            gpt_block_device(128, include_bytes!("../test/gpt_test_1.bin")),
            gpt_block_device(128, include_bytes!("../test/gpt_test_2.bin")),
        ];
        devs.sync_gpt_all(&mut |_, _, _| panic!("GPT sync failed"));

        assert_eq!(devs.partition_size(None, "boot_a").unwrap(), 8 * 1024);
        assert_eq!(devs.partition_size(Some(0), "boot_a").unwrap(), 8 * 1024);

        assert_eq!(devs.partition_size(None, "boot_b").unwrap(), 12 * 1024);
        assert_eq!(devs.partition_size(Some(0), "boot_b").unwrap(), 12 * 1024);

        assert_eq!(devs.partition_size(None, "vendor_boot_a").unwrap(), 4 * 1024);
        assert_eq!(devs.partition_size(Some(1), "vendor_boot_a").unwrap(), 4 * 1024);

        assert_eq!(devs.partition_size(None, "vendor_boot_b").unwrap(), 6 * 1024);
        assert_eq!(devs.partition_size(Some(1), "vendor_boot_b").unwrap(), 6 * 1024);

        assert!(devs.partition_size(Some(3), "boot_a").is_err());
    }

    /// A test helper for `AsMultiBlockDevices::read_gpt_partition`
    /// It verifies that data read partition `part` at offset `off` is the same as
    /// `expected[off..]`.
    fn check_read_partition(
        devs: &mut Vec<TestBlockDevice>,
        idx: Option<u64>,
        part: &str,
        off: u64,
        part_data: &[u8],
    ) {
        let expected = &part_data[off.try_into().unwrap()..];
        let mut out = vec![0u8; expected.len()];
        devs.read_gpt_partition(idx, part, off, &mut out[..]).unwrap();
        assert_eq!(out, expected.to_vec());
    }

    #[test]
    fn test_multi_block_gpt_read() {
        let off = 512u64; // Randomly selected offset.

        let mut devs = vec![
            gpt_block_device(128, include_bytes!("../test/gpt_test_1.bin")),
            gpt_block_device(128, include_bytes!("../test/gpt_test_2.bin")),
        ];
        devs.sync_gpt_all(&mut |_, _, _| panic!("GPT sync failed"));

        let expect_boot_a = include_bytes!("../test/boot_a.bin");
        let expect_boot_b = include_bytes!("../test/boot_b.bin");

        check_read_partition(&mut devs, Some(0), "boot_a", off, expect_boot_a);
        check_read_partition(&mut devs, Some(0), "boot_b", off, expect_boot_b);
        check_read_partition(&mut devs, None, "boot_a", off, expect_boot_a);
        check_read_partition(&mut devs, None, "boot_b", off, expect_boot_b);

        let expect_vendor_boot_a = include_bytes!("../test/vendor_boot_a.bin");
        let expect_vendor_boot_b = include_bytes!("../test/vendor_boot_b.bin");

        check_read_partition(&mut devs, Some(1), "vendor_boot_a", off, expect_vendor_boot_a);
        check_read_partition(&mut devs, Some(1), "vendor_boot_b", off, expect_vendor_boot_b);
        check_read_partition(&mut devs, None, "vendor_boot_a", off, expect_vendor_boot_a);
        check_read_partition(&mut devs, None, "vendor_boot_b", off, expect_vendor_boot_b);

        assert!(devs.read_gpt_partition(Some(1), "boot_a", off, &mut []).is_err())
    }

    /// A test helper for `AsMultiBlockDevices::write_gpt_partition`
    /// It verifies that `data[off..]` is correctly written to partition `part` at offset `off`.
    fn check_write_partition(
        devs: &mut Vec<TestBlockDevice>,
        idx: Option<u64>,
        part: &str,
        off: u64,
        data: &mut [u8],
    ) {
        let to_write = &mut data[off.try_into().unwrap()..];

        let mut out = vec![0u8; to_write.len()];
        devs.write_gpt_partition_mut(idx, part, off, to_write).unwrap();
        devs.read_gpt_partition(idx, part, off, &mut out[..]).unwrap();
        assert_eq!(out, to_write.to_vec());

        to_write.reverse();
        devs.write_gpt_partition(idx, part, off, to_write).unwrap();
        devs.read_gpt_partition(idx, part, off, &mut out[..]).unwrap();
        assert_eq!(out, to_write.to_vec());
    }

    #[test]
    fn test_multi_block_gpt_write() {
        let off = 512u64; // Randomly selected offset.

        let mut devs = vec![
            gpt_block_device(128, include_bytes!("../test/gpt_test_1.bin")),
            gpt_block_device(128, include_bytes!("../test/gpt_test_2.bin")),
        ];
        devs.sync_gpt_all(&mut |_, _, _| panic!("GPT sync failed"));

        let expect_boot_a = &mut include_bytes!("../test/boot_a.bin").to_vec();
        let expect_boot_b = &mut include_bytes!("../test/boot_b.bin").to_vec();

        expect_boot_a.reverse();
        expect_boot_b.reverse();
        check_write_partition(&mut devs, Some(0), "boot_a", off, expect_boot_a);
        check_write_partition(&mut devs, Some(0), "boot_b", off, expect_boot_b);
        expect_boot_a.reverse();
        expect_boot_b.reverse();
        check_write_partition(&mut devs, None, "boot_a", off, expect_boot_a);
        check_write_partition(&mut devs, None, "boot_b", off, expect_boot_b);

        let expect_vendor_boot_a = &mut include_bytes!("../test/vendor_boot_a.bin").to_vec();
        let expect_vendor_boot_b = &mut include_bytes!("../test/vendor_boot_b.bin").to_vec();

        expect_boot_a.reverse();
        expect_boot_b.reverse();
        check_write_partition(&mut devs, Some(1), "vendor_boot_a", off, expect_vendor_boot_a);
        check_write_partition(&mut devs, Some(1), "vendor_boot_b", off, expect_vendor_boot_b);
        expect_boot_a.reverse();
        expect_boot_b.reverse();
        check_write_partition(&mut devs, None, "vendor_boot_a", off, expect_vendor_boot_a);
        check_write_partition(&mut devs, None, "vendor_boot_b", off, expect_vendor_boot_b);

        assert!(devs.write_gpt_partition(Some(1), "boot_a", off, &mut []).is_err())
    }

    #[test]
    fn test_none_block_id_fail_with_non_unique_partition() {
        let mut devs = vec![
            gpt_block_device(128, include_bytes!("../test/gpt_test_1.bin")),
            gpt_block_device(128, include_bytes!("../test/gpt_test_1.bin")),
        ];
        devs.sync_gpt_all(&mut |_, _, _| panic!("GPT sync failed"));
        assert!(devs.read_gpt_partition(None, "boot_a", 0, &mut []).is_err());
        assert!(devs.write_gpt_partition_mut(None, "boot_a", 0, &mut []).is_err());
        assert!(devs.write_gpt_partition(None, "boot_a", 0, &mut []).is_err());
        assert!(devs.find_partition(None, "boot_a").is_err());
        assert!(devs.partition_size(None, "boot_a").is_err());
    }
}
