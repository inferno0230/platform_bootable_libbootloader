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

use core::cmp::min;
use core::ffi::CStr;
use core::str::Split;
use fastboot::{CommandError, FastbootImplementation, FastbootUtils, UploadBuilder};
use gbl_storage::{AsBlockDevice, AsMultiBlockDevices, GPT_NAME_LEN_U16};

mod vars;
use vars::{BlockDevice, Partition, Variable};

pub(crate) const GPT_NAME_LEN: usize = GPT_NAME_LEN_U16 * 2;

// Note: maximum partition argument length is:
// "<[u8; GPT_NAME_LEN]>:0xffffffffffffffff:0xffffffffffffffff"
pub(crate) const MAX_PARTITION_ARG_LEN: usize = GPT_NAME_LEN + 18 * 2 + 2;

#[derive(Debug, Copy, Clone)]
enum UploadDataType {
    Partition(([u8; MAX_PARTITION_ARG_LEN], u64)),
}

/// `GblFastboot` implements fastboot commands in the GBL context.
///
/// # The definition of a "GBL partition"
///
/// GBL assumes that it needs to manage multiple storage block devices that may or may not have GPT partitions. Therefore, in the context of GBL Fastboot, the notion of "partition" is extended to cover both GPT partitions and raw data range on a block device. GBL allows the following argument semantics for specifying a "GBL partition".
///
/// * "<part>[:<block id>]"".
///
///   This specifies a GPT partition named "<part>" on block device of ID "<block id>"". "<block id>" needs to be a hex string that fits into u64. The list of partitions, block devices and their IDs can be listed by "fastboot getvar all". If "<block id>" is not provided, GBL will check and only consider the it valid if the GPT partition is unique among all devices.
///
///   Examples: "boot_a", "boot_a:0x0", "boot_a:0".
///
/// * "<part>:[<block_id>]:[<offset>]".
///
///   Same as "<part>[:<block_id>]" but with an additional offset into the GPT partition. "<offset>" must be a hex string.
///
///   Examples: "boot_a:0:0x200", "boot_a::0x200", "boot_a::200"
///
/// * ":<block id>[:<offset>]".
///
///   This treats the entire block device "<block id>" as a raw data partition. An optional offset can be provided.
///
///   Examples: ":0", ":1", ":0:0x200".
pub struct GblFastboot<'a> {
    pub storage: &'a mut dyn AsMultiBlockDevices,
    upload_data_type: Option<UploadDataType>,
}

impl<'a> GblFastboot<'a> {
    /// Native GBL fastboot variables.
    const NATIVE_VARS: &'static [&'static dyn Variable] = &[
        &("version-bootloader", "1.0"), // Placeholder for now.
        &BlockDevice {},
        &Partition {},
    ];

    /// Creates a new instance.
    pub fn new(storage: &'a mut dyn AsMultiBlockDevices) -> Self {
        Self { storage: storage, upload_data_type: None }
    }

    /// Returns the storage object.
    ///
    /// `AsMultiBlockDevices` has methods with `Self: Sized` constraint. Thus we return a
    /// `&mut &mut dyn AsMultiBlockDevices` which also implements `AsMultiBlockDevices` but meets
    /// the `Sized` bound.
    pub fn storage(&mut self) -> &mut &'a mut dyn AsMultiBlockDevices {
        &mut self.storage
    }

    /// Reads from a GBL partition.
    pub fn read_gbl_partition(
        &mut self,
        args: Split<char>,
        offset: u64,
        out: &mut [u8],
    ) -> Result<(), CommandError> {
        let (part, id, offset) = self.parse_partition(args, offset)?;
        let devs = self.storage();
        Ok(match part {
            "" => devs.get(id)?.read(offset, out),
            gpt_part => devs.get(id)?.read_gpt_partition(gpt_part, offset, out),
        }?)
    }

    /// Write to a GBL partition.
    pub fn write_gbl_partition(
        &mut self,
        args: Split<char>,
        offset: u64,
        data: &mut [u8],
    ) -> Result<(), CommandError> {
        let (part, id, offset) = self.parse_partition(args, offset)?;
        let devs = self.storage();
        Ok(match part {
            "" => devs.get(id)?.write_mut(offset, data),
            gpt_part => devs.get(id)?.write_gpt_partition_mut(gpt_part, offset, data),
        }?)
    }

    /// Gets the size of a GBL partition.
    pub fn gbl_partition_size(&mut self, args: Split<char>) -> Result<u64, CommandError> {
        let (part, id, offset) = self.parse_partition(args, 0)?;
        let devs = self.storage();
        Ok(match part {
            "" => devs.get(id)?.total_size(),
            gpt_part => devs.get(id)?.partition_size(gpt_part),
        }?
        .checked_sub(offset)
        .ok_or("Offset overflows partition size")?)
    }

    /// Helper method used by `read_gbl_partition()/write_gbl_partition()`. It extracts and checks
    /// GPT partition name, block device ID and offset from the arguments.
    pub(crate) fn parse_partition<'b>(
        &mut self,
        mut args: Split<'b, char>,
        additional_offset: u64,
    ) -> Result<(&'b str, u64, u64), CommandError> {
        let devs = self.storage();
        let part = next_arg(&mut args, "").unwrap_or("");
        let blk_id = next_arg(&mut args, "").map(|v| hex_str_to_u64(v)).ok().transpose()?;
        let blk_id = match part {
            "" => blk_id.ok_or("Must provide a block device id")?,
            gpt_part => blk_id.map(|v| Ok(v)).unwrap_or_else(|| devs.check_part(gpt_part))?,
        };
        let part_offset =
            next_arg(&mut args, "").map(|v| hex_str_to_u64(v)).ok().transpose()?.unwrap_or(0);
        let offset = additional_offset
            .checked_add(part_offset)
            .ok_or::<CommandError>("Offset arithmetic overflow".into())?;
        Ok((part, blk_id, offset))
    }

    /// "oem fetch-ex <GBL partition> <size>"
    ///
    /// Prepare a <GBL partition> for upload.
    pub fn fetch_ex(&mut self, mut args: Split<char>) -> Result<(), CommandError> {
        let part = next_arg(&mut args, "Missing partition")?;
        let size = hex_str_to_u64(next_arg(&mut args, "Missing size")?)?;
        let mut part_arg = [0u8; MAX_PARTITION_ARG_LEN];
        (&mut part_arg[..])
            .get_mut(..part.len())
            .ok_or("Partition name too long")?
            .clone_from_slice(part.as_bytes());
        self.upload_data_type = Some(UploadDataType::Partition((part_arg, size)));
        Ok(())
    }
}

impl FastbootImplementation for GblFastboot<'_> {
    fn get_var(
        &mut self,
        var: &str,
        args: Split<char>,
        out: &mut [u8],
        _utils: &mut FastbootUtils,
    ) -> Result<usize, CommandError> {
        Self::NATIVE_VARS
            .iter()
            .find_map(|v| v.get(self, var, args.clone(), out).transpose())
            .ok_or::<CommandError>("No such variable".into())?
    }

    fn get_var_all(
        &mut self,
        f: &mut dyn FnMut(&str, &[&str], &str) -> Result<(), CommandError>,
        _utils: &mut FastbootUtils,
    ) -> Result<(), CommandError> {
        Self::NATIVE_VARS.iter().find_map(|v| v.get_all(self, f).err()).map_or(Ok(()), |e| Err(e))
    }

    fn upload(
        &mut self,
        upload_builder: UploadBuilder,
        utils: &mut FastbootUtils,
    ) -> Result<(), CommandError> {
        match self.upload_data_type.take().ok_or::<CommandError>("No data to upload".into())? {
            UploadDataType::Partition((part, size)) => {
                let part = CStr::from_bytes_until_nul(&part[..])?.to_str()?.split(':');
                let buffer = utils.take_download_buffer();
                let buffer_len = u64::try_from(buffer.len())
                    .map_err(|_| Into::<CommandError>::into("buffer size overflow u64"))?;
                let mut uploader = upload_builder.start(size)?;
                let mut sent = 0u64;
                while sent < size {
                    let to_send = min(size - sent, buffer_len);
                    self.read_gbl_partition(part.clone(), sent, &mut buffer[..to_usize(to_send)?])?;
                    uploader.upload(&mut buffer[..to_usize(to_send)?])?;
                    sent += to_send;
                }
            }
        }
        Ok(())
    }

    fn oem<'a>(
        &mut self,
        cmd: &str,
        utils: &mut FastbootUtils,
        res: &'a mut [u8],
    ) -> Result<&'a [u8], CommandError> {
        let cmd = cmd.trim();
        // For OEM command, we require that arguments are separated by spaces.
        let mut args = cmd.split(' ');
        match next_arg(&mut args, "Missing oem command")? {
            "fetch-ex" => self.fetch_ex(args).map(|_| &res[..0]),
            _ => Err("Unknown oem command".into()),
        }
    }
}

/// A helper to convert a hex string into u64.
pub(crate) fn hex_str_to_u64(s: &str) -> Result<u64, CommandError> {
    Ok(u64::from_str_radix(s.strip_prefix("0x").unwrap_or(s), 16)?)
}

/// A helper to check and fetch the next argument from a `Split` or fail with given message.
pub(crate) fn next_arg<'a>(args: &mut Split<'a, char>, err: &str) -> Result<&'a str, CommandError> {
    args.next().filter(|v| *v != "").ok_or(err.into())
}

/// Check and convert u64 into usize
fn to_usize(val: u64) -> Result<usize, CommandError> {
    val.try_into().map_err(|_| "u64 to usize overflow".into())
}

#[cfg(test)]
mod test {
    use super::*;
    use fastboot::test_utils::with_mock_upload_builder;
    use gbl_storage::{required_scratch_size, AsBlockDevice, BlockIo};
    use Vec;

    const BLOCK_SIZE: u64 = 512;
    const MAX_GPT_ENTRIES: u64 = 128;

    // TODO(b/329138620): Migrate to common storage test library once available.
    struct TestBlockIo(Vec<u8>);

    impl BlockIo for TestBlockIo {
        fn block_size(&mut self) -> u64 {
            BLOCK_SIZE
        }

        fn num_blocks(&mut self) -> u64 {
            u64::try_from(self.0.len()).unwrap() / BLOCK_SIZE
        }

        fn alignment(&mut self) -> u64 {
            BLOCK_SIZE
        }

        fn read_blocks(&mut self, blk_offset: u64, out: &mut [u8]) -> bool {
            out.clone_from_slice(
                &self.0[usize::try_from(blk_offset * BLOCK_SIZE).unwrap()..][..out.len()],
            );
            true
        }

        fn write_blocks(&mut self, blk_offset: u64, data: &[u8]) -> bool {
            self.0[usize::try_from(blk_offset * BLOCK_SIZE).unwrap()..][..data.len()]
                .clone_from_slice(data);
            true
        }
    }

    struct TestBlockDevice((TestBlockIo, Vec<u8>));

    impl AsBlockDevice for TestBlockDevice {
        fn with(&mut self, f: &mut dyn FnMut(&mut dyn BlockIo, &mut [u8], u64)) {
            f(&mut self.0 .0, &mut self.0 .1[..], MAX_GPT_ENTRIES)
        }
    }

    fn test_block_device(storage: &[u8]) -> TestBlockDevice {
        let mut io = TestBlockIo(Vec::from(storage));
        let scratch_size = required_scratch_size(&mut io, MAX_GPT_ENTRIES).unwrap();
        TestBlockDevice((io, vec![0u8; scratch_size]))
    }

    struct TestMultiBlockDevices(Vec<TestBlockDevice>);

    impl AsMultiBlockDevices for TestMultiBlockDevices {
        fn for_each_until(&mut self, f: &mut dyn FnMut(&mut dyn AsBlockDevice, u64) -> bool) {
            let _ = self
                .0
                .iter_mut()
                .enumerate()
                .find_map(|(idx, ele)| f(ele, u64::try_from(idx).unwrap()).then_some(()));
        }
    }

    /// Helper to test fastboot variable value.
    fn check_var(gbl_fb: &mut GblFastboot, var: &str, args: &str, expected: &str) {
        let mut dl_size = 0;
        let mut utils = FastbootUtils::new(&mut [], &mut dl_size, None);
        let mut out = vec![0u8; fastboot::MAX_RESPONSE_SIZE];
        assert_eq!(
            gbl_fb.get_var_as_str(var, args.split(':'), &mut out[..], &mut utils).unwrap(),
            expected
        );
    }

    #[test]
    fn test_get_var_partition_info() {
        let mut devs = TestMultiBlockDevices(vec![
            test_block_device(include_bytes!("../../../libstorage/test/gpt_test_1.bin")),
            test_block_device(include_bytes!("../../../libstorage/test/gpt_test_2.bin")),
        ]);
        devs.sync_gpt_all(&mut |_, _, _| panic!("GPT sync failed"));

        let mut gbl_fb = GblFastboot::new(&mut devs);

        check_var(&mut gbl_fb, "partition-size", "boot_a", "0x2000");
        check_var(&mut gbl_fb, "partition-size", "boot_a:", "0x2000");
        check_var(&mut gbl_fb, "partition-size", "boot_a::", "0x2000");
        check_var(&mut gbl_fb, "partition-size", "boot_a:0", "0x2000");
        check_var(&mut gbl_fb, "partition-size", "boot_a:0:", "0x2000");
        check_var(&mut gbl_fb, "partition-size", "boot_a::0", "0x2000");
        check_var(&mut gbl_fb, "partition-size", "boot_a:0:0", "0x2000");
        // Sub range partition.
        check_var(&mut gbl_fb, "partition-size", "boot_a::0x1000", "0x1000");

        check_var(&mut gbl_fb, "partition-size", "boot_b:0", "0x3000");
        check_var(&mut gbl_fb, "partition-size", "vendor_boot_a:1", "0x1000");
        check_var(&mut gbl_fb, "partition-size", "vendor_boot_b:1", "0x1800");

        let mut dl_size = 0;
        let mut utils = FastbootUtils::new(&mut [], &mut dl_size, None);
        let mut out = vec![0u8; fastboot::MAX_RESPONSE_SIZE];
        assert!(gbl_fb
            .get_var_as_str("partition", "non-existent".split(':'), &mut out[..], &mut utils)
            .is_err());
    }

    #[test]
    fn test_get_var_all() {
        let mut devs = TestMultiBlockDevices(vec![
            test_block_device(include_bytes!("../../../libstorage/test/gpt_test_1.bin")),
            test_block_device(include_bytes!("../../../libstorage/test/gpt_test_2.bin")),
        ]);
        devs.sync_gpt_all(&mut |_, _, _| panic!("GPT sync failed"));
        let mut gbl_fb = GblFastboot::new(&mut devs);

        let mut dl_size = 0;
        let mut utils = FastbootUtils::new(&mut [], &mut dl_size, None);
        let mut out: Vec<String> = Default::default();
        gbl_fb
            .get_var_all(
                &mut |name, args, val| {
                    out.push(format!("{}:{}: {}", name, args.join(":"), val));
                    Ok(())
                },
                &mut utils,
            )
            .unwrap();
        assert_eq!(
            out,
            [
                "version-bootloader:: 1.0",
                "block-device:0:total-blocks: 0x80",
                "block-device:0:block-size: 0x200",
                "block-device:1:total-blocks: 0x100",
                "block-device:1:block-size: 0x200",
                "partition-size:boot_a:0: 0x2000",
                "partition-type:boot_a:0: raw",
                "partition-size:boot_b:0: 0x3000",
                "partition-type:boot_b:0: raw",
                "partition-size:vendor_boot_a:1: 0x1000",
                "partition-type:vendor_boot_a:1: raw",
                "partition-size:vendor_boot_b:1: 0x1800",
                "partition-type:vendor_boot_b:1: raw"
            ]
        );
    }

    #[test]
    fn test_oem_fetch_ex_invalid_partition_arg() {
        let mut devs = TestMultiBlockDevices(vec![test_block_device(include_bytes!(
            "../../../libstorage/test/gpt_test_1.bin"
        ))]);
        let mut gbl_fb = GblFastboot::new(&mut devs);
        let mut dl_size = 0; // Placeholder
        let mut utils = FastbootUtils::new(&mut [], &mut dl_size, None);
        assert!(gbl_fb.oem("fetch-ex :", &mut utils, &mut []).is_err());
        assert!(gbl_fb.oem("fetch-ex ::", &mut utils, &mut []).is_err());
    }

    /// A helper for testing fetch_ex and upload.
    fn check_upload(fb: &mut GblFastboot, fetch_ex_cmd: &str, expected: &[u8]) {
        // Prepare a `FastbootUtils` that contains a download_buffer used for upload.
        let mut dl_size = 0; // Placeholder
        let mut download_buffer = vec![0u8; core::cmp::max(1, expected.len() / 2)];
        let mut utils = FastbootUtils::new(&mut download_buffer[..], &mut dl_size, None);
        fb.oem(fetch_ex_cmd, &mut utils, &mut []).unwrap();
        let mut upload_out = vec![0u8; expected.len()];
        let (uploaded, remain) = with_mock_upload_builder(&mut upload_out[..], |upload_builder| {
            fb.upload(upload_builder, &mut utils).unwrap();
        });
        assert_eq!(upload_out, expected);
        assert_eq!(uploaded, expected.len());
        assert_eq!(remain, 0);
    }

    /// A helper for testing raw block upload. It verifies that data read from block device
    /// `blk_id` at offset `off` for `size` number of bytes is the same as `disk[off..][..size]`
    fn check_blk_upload(fb: &mut GblFastboot, blk_id: u64, off: usize, size: usize, disk: &[u8]) {
        let cmd = format!("fetch-ex :{:#x}:{:#x} {:#x}", blk_id, off, size);
        check_upload(fb, cmd.as_str(), &disk[off..][..size])
    }

    #[test]
    fn test_oem_fetch_ex_raw_block() {
        let disk_0 = include_bytes!("../../../libstorage/test/gpt_test_1.bin");
        let disk_1 = include_bytes!("../../../libstorage/test/gpt_test_2.bin");
        let mut devs =
            TestMultiBlockDevices(vec![test_block_device(disk_0), test_block_device(disk_1)]);
        devs.sync_gpt_all(&mut |_, _, _| panic!("GPT sync failed"));
        let mut gbl_fb = GblFastboot::new(&mut devs);

        let off = 512;
        let size = 512;
        check_blk_upload(&mut gbl_fb, 0, off, size, disk_0);
        check_blk_upload(&mut gbl_fb, 1, off, size, disk_1);
    }

    /// A helper for testing uploading GPT partition. It verifies that data read from GPT partition
    /// `part` at disk `blk_id` at offset `off` for `size` number of bytes is the same as
    /// `partition_data[off..][..size]`.
    fn check_gpt_upload(
        fb: &mut GblFastboot,
        part: &str,
        off: Option<usize>,
        size: usize,
        blk_id: Option<u64>,
        partition_data: &[u8],
    ) {
        let off_str = off.map_or("".to_string(), |v| format!("{:#x}", v));
        let blk_id = blk_id.map_or("".to_string(), |v| format!("{:#x}", v));
        let cmd = format!("fetch-ex {}:{}:{} {:#x}", part, blk_id, off_str, size);
        check_upload(fb, cmd.as_str(), &partition_data[off.unwrap_or(0)..][..size])
    }

    #[test]
    fn test_oem_fetch_ex_gpt_partition() {
        let mut devs = TestMultiBlockDevices(vec![
            test_block_device(include_bytes!("../../../libstorage/test/gpt_test_1.bin")),
            test_block_device(include_bytes!("../../../libstorage/test/gpt_test_2.bin")),
        ]);
        devs.sync_gpt_all(&mut |_, _, _| panic!("GPT sync failed"));
        let mut gbl_fb = GblFastboot::new(&mut devs);

        let expect_boot_a = include_bytes!("../../../libstorage/test/boot_a.bin");
        let expect_boot_b = include_bytes!("../../../libstorage/test/boot_b.bin");
        let expect_vendor_boot_a = include_bytes!("../../../libstorage/test/vendor_boot_a.bin");
        let expect_vendor_boot_b = include_bytes!("../../../libstorage/test/vendor_boot_b.bin");

        let size = 512;

        // No offset
        let off = None;
        check_gpt_upload(&mut gbl_fb, "boot_a", off, size, Some(0), expect_boot_a);
        check_gpt_upload(&mut gbl_fb, "boot_b", off, size, Some(0), expect_boot_b);
        check_gpt_upload(&mut gbl_fb, "vendor_boot_a", off, size, Some(1), expect_vendor_boot_a);
        check_gpt_upload(&mut gbl_fb, "vendor_boot_b", off, size, Some(1), expect_vendor_boot_b);

        // With offset
        let off = Some(512);
        check_gpt_upload(&mut gbl_fb, "boot_a", off, size, Some(0), expect_boot_a);
        check_gpt_upload(&mut gbl_fb, "boot_b", off, size, Some(0), expect_boot_b);
        check_gpt_upload(&mut gbl_fb, "vendor_boot_a", off, size, Some(1), expect_vendor_boot_a);
        check_gpt_upload(&mut gbl_fb, "vendor_boot_b", off, size, Some(1), expect_vendor_boot_b);

        // No block device id
        check_gpt_upload(&mut gbl_fb, "boot_a", off, size, None, expect_boot_a);
        check_gpt_upload(&mut gbl_fb, "boot_b", off, size, None, expect_boot_b);
        check_gpt_upload(&mut gbl_fb, "vendor_boot_a", off, size, None, expect_vendor_boot_a);
        check_gpt_upload(&mut gbl_fb, "vendor_boot_b", off, size, None, expect_vendor_boot_b);

        // Test that upload data type is reset.
        let _ = with_mock_upload_builder(&mut [], |upload_builder| {
            let mut dl_size = 0; // Placeholder
            let mut utils = FastbootUtils::new(&mut [], &mut dl_size, None);
            assert!(gbl_fb.upload(upload_builder, &mut utils).is_err());
        });
    }

    #[test]
    fn test_oem_fetch_ex_fail_on_no_data_staged() {
        let mut devs = TestMultiBlockDevices(vec![
            test_block_device(include_bytes!("../../../libstorage/test/gpt_test_1.bin")),
            test_block_device(include_bytes!("../../../libstorage/test/gpt_test_2.bin")),
        ]);
        devs.sync_gpt_all(&mut |_, _, _| panic!("GPT sync failed"));
        let mut gbl_fb = GblFastboot::new(&mut devs);
        let _ = with_mock_upload_builder(&mut [], |upload_builder| {
            let mut dl_size = 0; // Placeholder
            let mut utils = FastbootUtils::new(&mut [], &mut dl_size, None);
            assert!(gbl_fb.upload(upload_builder, &mut utils).is_err());
        });
    }

    #[test]
    fn test_partition_parse_fail_on_non_unique_partition() {
        let mut devs = TestMultiBlockDevices(vec![
            test_block_device(include_bytes!("../../../libstorage/test/gpt_test_1.bin")),
            test_block_device(include_bytes!("../../../libstorage/test/gpt_test_1.bin")),
        ]);
        devs.sync_gpt_all(&mut |_, _, _| panic!("GPT sync failed"));
        let mut gbl_fb = GblFastboot::new(&mut devs);
        let mut dl_size = 0; // Placeholder
        let mut utils = FastbootUtils::new(&mut [], &mut dl_size, None);
        assert!(gbl_fb.oem("fetch-ex boot_a", &mut utils, &mut []).is_err());
    }
}
