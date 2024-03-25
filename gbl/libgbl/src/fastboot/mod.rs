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

/// `GblFbPartition` represents a GBL Fastboot partition.
#[derive(Debug, Copy, Clone)]
pub(crate) struct GblFbPartition {
    part: [u8; GPT_NAME_LEN], // GPT partition if it is a non-null string, raw block otherwise.
    blk_id: u64,
    offset: u64,
    size: u64, // Pre-computed size.
}

impl GblFbPartition {
    pub fn part(&self) -> &str {
        // The construction is guaranteed to give a valid UTF8 string.
        CStr::from_bytes_until_nul(&self.part[..]).unwrap().to_str().unwrap()
    }
}

/// `UploadDataType` represents the type of data to be uploaded for the next upload command.
#[derive(Debug, Copy, Clone)]
enum UploadDataType {
    Partition((GblFbPartition, u64)),
}

/// `GblFbPartitionIo` provides read/write/size method for a GBL Fastboot partition.
pub(crate) struct GblFbPartitionIo<'a> {
    part: GblFbPartition,
    devs: &'a mut dyn AsMultiBlockDevices,
}

impl GblFbPartitionIo<'_> {
    /// Reads from the GBL Fastboot partition.
    pub fn read(&mut self, offset: u64, out: &mut [u8]) -> Result<(), CommandError> {
        let mut dev = (&mut self.devs).get(self.part.blk_id)?;
        let offset = add(offset, self.part.offset)?;
        Ok(match self.part.part() {
            "" => dev.read(offset, out),
            part => dev.read_gpt_partition(part, offset, out),
        }?)
    }

    /// Writes to the GBL Fastboot partition.
    pub fn write(&mut self, offset: u64, data: &mut [u8]) -> Result<(), CommandError> {
        let mut dev = (&mut self.devs).get(self.part.blk_id)?;
        let offset = add(offset, self.part.offset)?;
        Ok(match self.part.part() {
            "" => dev.write(offset, data),
            part => dev.write_gpt_partition_mut(part, offset, data),
        }?)
    }

    /// Returns the size of the GBL Fastboot partition.
    pub fn size(&mut self) -> u64 {
        self.part.size
    }
}

/// `GblFastboot` implements fastboot commands in the GBL context.
///
/// # The definition of a "GBL Fastboot partition"
///
/// GBL Fastboot assumes that it needs to manage multiple storage block devices that may or may not use GPT. Therefore, in the context of GBL Fastboot, the notion of "partition" is extended to cover both GPT partitions and raw data ranges on a block device. Specifically, the following semantics are introduced to specify a GBL Fastboot partition.
///
/// * "<part>[:<block id>]".
///
///   This specifies a GPT partition named "<part>" on the block device of ID "<block id>"". "<block id>" must be a hex string of a 64bit integer. If "<block id>" is not provided, GBL will check and only consider it valid if the GPT partition is unique among all devices. The list of partitions, block devices and their IDs can be listed by "fastboot getvar all".
///
///   Examples: "boot_a", "boot_a:0x0", "boot_a:0".
///
/// * "<part>:[<block_id>]:[<offset>]".
///
///   Same as "<part>[:<block_id>]" but additionally accepts an offset in number of bytes into the GPT partition. "<offset>" must be a hex string of a 64bit integer.
///
///   Examples: "boot_a:0:0x200", "boot_a::0x200", "boot_a::200"
///
/// * ":<block id>[:<offset>]".
///
///   This treats the entire block device "<block id>" as a raw data partition. An optional offset in number of bytes can be provided.
///
///   Examples: ":0", ":1", ":0:0x200".
///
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

    /// Creates an instance of `GblFbPartitionIO`
    pub(crate) fn partition_io(&mut self, part: GblFbPartition) -> GblFbPartitionIo {
        GblFbPartitionIo { part: part, devs: self.storage() }
    }

    /// Parses and checks partition name, block device ID and offset from the arguments and
    /// returns an instance of `GblFbPartition`.
    pub(crate) fn parse_partition<'b>(
        &mut self,
        mut args: Split<'b, char>,
    ) -> Result<GblFbPartition, CommandError> {
        let devs = self.storage();
        // Copies over partition name string
        let part = next_arg(&mut args, "").unwrap_or("");
        let mut part_str = [0u8; GPT_NAME_LEN];
        part_str
            .get_mut(..part.len())
            .ok_or("Partition name too long")?
            .clone_from_slice(part.as_bytes());
        // Checks block device ID.
        let blk_id = next_arg(&mut args, "").map(|v| hex_str_to_u64(v)).ok().transpose()?;
        let (blk_id, size) = match part {
            "" => {
                let blk_id = blk_id.ok_or("Must provide a block device ID")?;
                (blk_id, devs.get(blk_id)?.total_size()?)
            }
            gpt => match blk_id {
                Some(id) => (id, devs.get(id)?.find_partition(gpt)?.size()?),
                _ => {
                    devs.check_part(gpt).map(|(id, p)| Ok::<_, CommandError>((id, p.size()?)))??
                }
            },
        };
        // Parses offset
        let offset =
            next_arg(&mut args, "").map(|v| hex_str_to_u64(v)).ok().transpose()?.unwrap_or(0);
        let size = size.checked_sub(offset).ok_or("Offset overflows")?;

        Ok(GblFbPartition { part: part_str, blk_id: blk_id, offset: offset, size: size })
    }

    /// "oem fetch-ex <GBL Fastboot partition> <size>"
    ///
    /// Prepare a <GBL Fastboot partition> to upload in the next upload command.
    pub fn fetch_ex(&mut self, mut args: Split<char>) -> Result<(), CommandError> {
        let part = next_arg(&mut args, "Missing partition")?;
        let size = hex_str_to_u64(next_arg(&mut args, "Missing size")?)?;
        let part = self.parse_partition(part.split(':'))?;
        match self.partition_io(part).size() < size {
            true => Err("Size overflow".into()),
            _ => {
                self.upload_data_type = Some(UploadDataType::Partition((part, size)));
                Ok(())
            }
        }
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
                let buffer = utils.take_download_buffer();
                let buffer_len = u64::try_from(buffer.len())
                    .map_err::<CommandError, _>(|_| "buffer size overflow".into())?;
                let mut uploader = upload_builder.start(size)?;
                let mut sent = 0u64;
                while sent < size {
                    let to_send = min(size - sent, buffer_len);
                    self.partition_io(part).read(sent, &mut buffer[..to_usize(to_send)?])?;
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
    val.try_into().map_err(|_| "Overflow".into())
}

/// Add two u64 integers and check overflow
fn add(lhs: u64, rhs: u64) -> Result<u64, CommandError> {
    lhs.checked_add(rhs).ok_or("Overflow".into())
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

        // Check different semantics
        check_var(&mut gbl_fb, "partition-size", "boot_a", "0x2000");
        check_var(&mut gbl_fb, "partition-size", "boot_a:", "0x2000");
        check_var(&mut gbl_fb, "partition-size", "boot_a::", "0x2000");
        check_var(&mut gbl_fb, "partition-size", "boot_a:0", "0x2000");
        check_var(&mut gbl_fb, "partition-size", "boot_a:0:", "0x2000");
        check_var(&mut gbl_fb, "partition-size", "boot_a::0", "0x2000");
        check_var(&mut gbl_fb, "partition-size", "boot_a:0:0", "0x2000");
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
        devs.sync_gpt_all(&mut |_, _, _| panic!("GPT sync failed"));
        let mut gbl_fb = GblFastboot::new(&mut devs);
        let mut dl_size = 0; // Placeholder
        let mut utils = FastbootUtils::new(&mut [], &mut dl_size, None);

        // Missing arguments.
        assert!(gbl_fb.oem("fetch-ex : 0x200", &mut utils, &mut []).is_err());
        assert!(gbl_fb.oem("fetch-ex :: 0x200", &mut utils, &mut []).is_err());

        // Partition does not exists.
        assert!(gbl_fb.oem("fetch-ex vendor_boot_a:: 0x200", &mut utils, &mut []).is_err());

        // Offset overflows.
        assert!(gbl_fb.oem("fetch-ex boot_a::0x2001 0x200", &mut utils, &mut []).is_err());

        // Size overflows.
        assert!(gbl_fb.oem("fetch-ex boot_a 0x3000", &mut utils, &mut []).is_err());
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
    /// `blk_id` in range [`off`, `off`+`size`) is the same as `disk[off..][..size]`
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
    /// `part` at disk `blk_id` in range [`off`, `off`+`size`) is the same as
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
