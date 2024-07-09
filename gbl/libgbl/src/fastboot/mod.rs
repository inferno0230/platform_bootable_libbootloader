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

//! Fastboot backend for libgbl.

use core::{cmp::min, future::Future, mem::swap, str::Split};
use fastboot::{
    next_arg, next_arg_u64, CommandError, FastbootImplementation, FastbootUtils, UploadBuilder,
    Uploader, VarSender,
};
use gbl_async::yield_now;
use gbl_storage::{AsyncBlockDevice, BlockIoAsync, GPT_NAME_LEN_U16};
use safemath::SafeNum;

mod vars;
use vars::{fb_vars_get, fb_vars_get_all};

mod sparse;
use sparse::{is_sparse_image, write_sparse_image};

mod shared_resource;
pub use shared_resource::{GblFbBlockDevice, GblFbDownloadBuffer, GblFbResource};
use shared_resource::{ScopedGblFbBlockDevice, ScopedGblFbDownloadBuffer};

pub(crate) const GPT_NAME_LEN_U8: usize = GPT_NAME_LEN_U16 * 2;

/// `GblFbPartition` represents any sub window of a block device..
#[derive(Debug, Copy, Clone)]
pub(crate) struct GblFbPartition {
    // The offset where the window starts.
    window_start: u64,
    // The size of the window.
    window_size: u64,
}

impl GblFbPartition {
    /// Returns the partition size
    pub fn size(&self) -> u64 {
        self.window_size
    }

    /// Checks a given subrange and returns the absolute offset.
    fn check_range(&self, off: u64, size: usize) -> Result<u64, CommandError> {
        let off = SafeNum::from(off);
        match u64::try_from(off + size).unwrap() > self.window_size {
            true => Err("Out of range".into()),
            _ => Ok((off + self.window_start).try_into().unwrap()),
        }
    }
}

/// Writes to a GBL Fastboot partition.
async fn write_fb_partition<T: BlockIoAsync>(
    blk: &mut AsyncBlockDevice<'_, T>,
    part: GblFbPartition,
    off: u64,
    data: &mut [u8],
) -> Result<(), CommandError> {
    Ok(blk.write(part.check_range(off, data.len())?, data).await?)
}

/// Reads from a GBL Fastboot partition.
async fn read_fb_partition<T: BlockIoAsync>(
    blk: &mut AsyncBlockDevice<'_, T>,
    part: GblFbPartition,
    off: u64,
    out: &mut [u8],
) -> Result<(), CommandError> {
    Ok(blk.read(part.check_range(off, out.len())?, out).await?)
}

/// `TasksExecutor` provides interfaces for spawning and scheduling async tasks.
pub trait TasksExecutor<'a> {
    /// Spawns a new task.
    fn spawn_task(&self, task: impl Future<Output = ()> + 'a) -> Result<(), CommandError>;
}

/// `GblFastboot` implements fastboot commands in the GBL context.
pub struct GblFastboot<'a, 'b, T: TasksExecutor<'b>, B: BlockIoAsync> {
    task_executor: &'a T,
    shared_resource: &'b GblFbResource<'b, B>,
    current_download_buffer: Option<ScopedGblFbDownloadBuffer<'b, 'b, B>>,
}

impl<'a, 'b, T: TasksExecutor<'b>, B: BlockIoAsync> GblFastboot<'a, 'b, T, B> {
    /// Creates a new instance.
    pub fn new(task_executor: &'a T, shared_resource: &'b GblFbResource<'b, B>) -> Self {
        Self { task_executor, shared_resource, current_download_buffer: None }
    }

    /// Returns the shared state.
    pub fn shared_resource(&self) -> &'b GblFbResource<'b, B> {
        self.shared_resource
    }

    /// Returns the task executor.
    pub fn task_executor(&self) -> &'a T {
        self.task_executor
    }

    /// Parses and checks the partition argument and returns the block device index and a
    /// `GblFbPartition`.
    pub(crate) fn parse_partition(
        &mut self,
        mut args: Split<char>,
    ) -> Result<(usize, GblFbPartition), CommandError> {
        let part = next_arg(&mut args, Ok(""))?;
        // Parses block device ID.
        let blk_id = next_arg_u64(&mut args, Err("".into())).ok();
        let blk_id = blk_id.map(|v| usize::try_from(v)).transpose()?;
        // Parses offset.
        let window_start = next_arg_u64(&mut args, Ok(0))?;
        // Resolves blk_id and computes absolute offset and maximum end position.
        let (blk_id, window_start, max_end) = match part {
            "" => {
                // Raw block.
                let blk_id = blk_id.ok_or("Must provide a block device ID")?;
                (blk_id, window_start, self.shared_resource.blk_info(blk_id).total_size()?)
            }
            gpt => {
                // GPT partition.
                let (blk_id, ptn) = match blk_id {
                    Some(id) => (id, self.shared_resource.find_partition(id, gpt)?),
                    _ => self.shared_resource.check_part(gpt)?,
                };
                let (_, end) = ptn.absolute_range()?;
                let window_start = ptn.check_range(window_start, 0)?;
                (blk_id, window_start, end)
            }
        };
        // Parses size. If not given, use the max size computed from max end position.
        let max_window_size = (SafeNum::from(max_end) - window_start).try_into()?;
        let window_size = next_arg_u64(&mut args, Ok(max_window_size))?;
        match window_size > max_window_size {
            true => Err("Out of range".into()),
            _ => Ok((blk_id, GblFbPartition { window_start, window_size })),
        }
    }

    /// Checks and waits until a download buffer is allocated.
    pub async fn ensure_download_buffer(&mut self) -> &mut [u8] {
        while self.current_download_buffer.is_none() {
            self.current_download_buffer = self.shared_resource.find_download_buffer();
            match self.current_download_buffer.is_some() {
                true => break,
                _ => yield_now().await,
            }
        }
        self.current_download_buffer.as_mut().unwrap()
    }

    /// Checks and waits until a block device is taken.
    async fn ensure_block_device(
        &self,
        blk_idx: usize,
    ) -> Result<ScopedGblFbBlockDevice<'b, 'b, B>, CommandError> {
        loop {
            match self.shared_resource.blk_take(blk_idx)? {
                None => yield_now().await,
                Some(v) => return Ok(v),
            }
        }
    }
}
impl<'b, T: TasksExecutor<'b>, B: BlockIoAsync> FastbootImplementation
    for GblFastboot<'_, 'b, T, B>
{
    async fn get_var(
        &mut self,
        var: &str,
        args: Split<'_, char>,
        out: &mut [u8],
        _utils: &mut impl FastbootUtils,
    ) -> Result<usize, CommandError> {
        Ok(fb_vars_get(self, var, args, out).await?.ok_or("No such variable")?)
    }

    async fn get_var_all(
        &mut self,
        var_logger: &mut impl VarSender,
        _utils: &mut impl FastbootUtils,
    ) -> Result<(), CommandError> {
        fb_vars_get_all(self, var_logger).await
    }

    /// Backend for getting download buffer
    async fn get_download_buffer(&mut self) -> &mut [u8] {
        self.ensure_download_buffer().await
    }

    async fn flash(
        &mut self,
        part: &str,
        utils: &mut impl FastbootUtils,
    ) -> Result<(), CommandError> {
        let (blk_idx, part) = self.parse_partition(part.split(':'))?;
        let mut blk = self.ensure_block_device(blk_idx).await?;
        let mut download_buffer = self.current_download_buffer.take().ok_or("No download")?;
        let download_data_size = utils.download_data_size();
        let shared_ref = self.shared_resource;
        match is_sparse_image(&download_buffer) {
            Ok(_) => self.task_executor.spawn_task(async move {
                let mut writer = (part, &mut blk);
                // Passes the entire download buffer so that more can be used as fill buffer.
                let res = write_sparse_image(&mut download_buffer, &mut writer).await.map(|_| ());
                blk.set_error(res);
            }),
            _ => self.task_executor.spawn_task(async move {
                let data = &mut download_buffer[..download_data_size];
                let res = write_fb_partition(&mut blk, part, 0, data).await;
                blk.set_error(res);
            }),
        }?;

        // Checks if block is ready already and returns errors. This can be the case when the block
        // runs into early errors or its operation is in fact blocking.
        match self.shared_resource.blk_take(blk_idx) {
            Err(_) => self.shared_resource.blk_take_err(blk_idx),
            _ => Ok(()),
        }
    }

    async fn upload(
        &mut self,
        _: impl UploadBuilder,
        _: &mut impl FastbootUtils,
    ) -> Result<(), CommandError> {
        Err("Unimplemented".into())
    }

    async fn fetch(
        &mut self,
        part: &str,
        offset: u64,
        size: u64,
        upload_builder: impl UploadBuilder,
        utils: &mut impl FastbootUtils,
    ) -> Result<(), CommandError> {
        let (blk_id, part) = self.parse_partition(part.split(':'))?;

        // Waits until the block device and a download buffer is ready.
        let mut blk = self.ensure_block_device(blk_id).await?;
        let buffer = self.ensure_download_buffer().await;
        // Prepare upload and read buffers.
        const MAX_CHUNK_SIZE: u64 = 5 * 1024 * 1024; // 5MB
        let chunk_sz = min(MAX_CHUNK_SIZE, u64::try_from(buffer.len() / 2)?);
        if chunk_sz == 0 {
            return Err("Bad download buffer".into());
        }
        let (mut upload_buf, mut read_buf) = buffer.split_at_mut(chunk_sz.try_into()?);
        // Start uploading.
        let end = add(offset, size)?;
        let mut upload_curr = offset;
        let mut upload_size = 0;
        let mut uploader = upload_builder.start(size).await?;
        while upload_curr < end {
            let read_curr = upload_curr + upload_size;
            let to_read = min(chunk_sz, end - read_curr);
            // Upload previous chunk while reading next chunk.
            let (read_res, upload_res) = gbl_async::join(
                read_fb_partition(&mut blk, part, read_curr, &mut read_buf[..to_read.try_into()?]),
                uploader.upload(&mut upload_buf[..upload_size.try_into()?]),
            )
            .await;
            read_res.and(upload_res)?;
            upload_curr += upload_size;
            upload_size = to_read;
            swap(&mut upload_buf, &mut read_buf);
        }
        Ok(())
    }

    async fn oem<'a>(
        &mut self,
        _cmd: &str,
        utils: &mut impl FastbootUtils,
        _res: &'a mut [u8],
    ) -> Result<&'a [u8], CommandError> {
        let _ = utils.send_info("GBL OEM not implemented yet").await?;
        Err("Unimplemented".into())
    }
}

/// Check and convert u64 into usize
fn to_usize(val: u64) -> Result<usize, CommandError> {
    val.try_into().map_err(|_| "Overflow".into())
}

/// Add two u64 integers and check overflow
fn add(lhs: u64, rhs: u64) -> Result<u64, CommandError> {
    lhs.checked_add(rhs).ok_or("Overflow".into())
}

/// Subtracts two u64 integers and check overflow
fn sub(lhs: u64, rhs: u64) -> Result<u64, CommandError> {
    lhs.checked_sub(rhs).ok_or("Overflow".into())
}

#[cfg(test)]
mod test {
    use super::*;
    use fastboot::{test_utils::TestUploadBuilder, TransportError};
    use gbl_async::block_on;
    use gbl_storage_testlib::{TestBlockDevice, TestBlockDeviceBuilder, TestBlockIo};
    use std::string::String;
    use Vec;

    /// A test implementation of FastbootUtils.
    #[derive(Default)]
    struct TestFastbootUtils {
        download_data_size: usize,
    }

    impl TestFastbootUtils {
        pub fn new(download_data_size: usize) -> Self {
            Self { download_data_size }
        }
    }

    impl FastbootUtils for TestFastbootUtils {
        // Returns the size of the most recent download.
        fn download_data_size(&self) -> usize {
            self.download_data_size
        }

        /// Sends a Fastboot "INFO<`msg`>" packet.
        async fn send_info(&mut self, _: &str) -> Result<(), CommandError> {
            Ok(())
        }

        /// Returns transport errors if there are any.
        fn transport_error(&self) -> Result<(), TransportError> {
            Ok(())
        }
    }

    /// An implementation of `TasksExecutor` that spawns a new task by simply running it until
    /// completion.
    #[derive(Default)]
    struct NoopTaskExecutor {}

    impl<'a> TasksExecutor<'a> for NoopTaskExecutor {
        fn spawn_task(&self, task: impl Future<Output = ()> + 'a) -> Result<(), CommandError> {
            Ok(block_on(task))
        }
    }

    type TestGblFastboot<'a, 'b> = GblFastboot<'a, 'b, NoopTaskExecutor, &'b mut TestBlockIo>;

    /// A helper to create an array of `GblFbBlockDevice` and `GblFbDownloadBuffer` for creating
    /// `GblFbResource`.
    fn create_shared_resource<'a>(
        blks: &'a mut Vec<TestBlockDevice>,
        dl_buffers: &'a mut Vec<Vec<u8>>,
    ) -> (Vec<GblFbBlockDevice<'a, &'a mut TestBlockIo>>, Vec<GblFbDownloadBuffer<'a>>) {
        (
            blks.iter_mut().map(|v| GblFbBlockDevice::new(v.as_gpt_dev())).collect::<Vec<_>>(),
            dl_buffers.iter_mut().map(|v| v.as_mut_slice().into()).collect::<Vec<_>>(),
        )
    }

    /// A helper to sync all GPTs
    fn sync_gpt_all<B: BlockIoAsync>(shared_resource: &GblFbResource<B>) {
        (0..shared_resource.num_blks()).for_each(|v| shared_resource.sync_gpt(v).unwrap());
    }

    /// Helper to test fastboot variable value.
    fn check_var(gbl_fb: &mut TestGblFastboot, var: &str, args: &str, expected: &str) {
        let mut utils: TestFastbootUtils = Default::default();
        let mut out = vec![0u8; fastboot::MAX_RESPONSE_SIZE];
        assert_eq!(
            block_on(gbl_fb.get_var_as_str(var, args.split(':'), &mut out[..], &mut utils))
                .unwrap(),
            expected,
        );
    }

    /// A helper to set the download content.
    fn set_download(gbl_fb: &mut TestGblFastboot, data: &[u8], utils: &mut TestFastbootUtils) {
        block_on(gbl_fb.ensure_download_buffer());
        gbl_fb.current_download_buffer.as_mut().unwrap()[..data.len()].clone_from_slice(data);
        utils.download_data_size = data.len();
    }

    #[test]
    fn test_get_var_partition_info() {
        let mut devs = vec![
            include_bytes!("../../../libstorage/test/gpt_test_1.bin").as_slice().into(),
            include_bytes!("../../../libstorage/test/gpt_test_2.bin").as_slice().into(),
        ];
        let mut dl_buffers = vec![vec![0u8; 128 * 1024]; 1];
        let (mut blks, mut dl_buffers) = create_shared_resource(&mut devs, &mut dl_buffers);
        let shared_resource = GblFbResource::new(&mut blks[..], &mut dl_buffers[..]);
        sync_gpt_all(&shared_resource);
        let task_executor = NoopTaskExecutor {};
        let mut gbl_fb = GblFastboot::new(&task_executor, &shared_resource);

        // Check different semantics
        check_var(&mut gbl_fb, "partition-size", "boot_a", "0x2000");
        check_var(&mut gbl_fb, "partition-size", "boot_a:", "0x2000");
        check_var(&mut gbl_fb, "partition-size", "boot_a::", "0x2000");
        check_var(&mut gbl_fb, "partition-size", "boot_a:::", "0x2000");
        check_var(&mut gbl_fb, "partition-size", "boot_a:0", "0x2000");
        check_var(&mut gbl_fb, "partition-size", "boot_a:0:", "0x2000");
        check_var(&mut gbl_fb, "partition-size", "boot_a::0", "0x2000");
        check_var(&mut gbl_fb, "partition-size", "boot_a:0:0", "0x2000");
        check_var(&mut gbl_fb, "partition-size", "boot_a::0x1000", "0x1000");

        check_var(&mut gbl_fb, "partition-size", "boot_b:0", "0x3000");
        check_var(&mut gbl_fb, "partition-size", "vendor_boot_a:1", "0x1000");
        check_var(&mut gbl_fb, "partition-size", "vendor_boot_b:1", "0x1800");

        let mut utils: TestFastbootUtils = Default::default();
        let mut out = vec![0u8; fastboot::MAX_RESPONSE_SIZE];
        assert!(block_on(gbl_fb.get_var_as_str(
            "partition",
            "non-existent".split(':'),
            &mut out[..],
            &mut utils
        ))
        .is_err());
    }

    /// `TestVarSender` implements `TestVarSender`. It stores outputs in a vector of string.
    struct TestVarSender(Vec<String>);

    impl VarSender for TestVarSender {
        async fn send(&mut self, name: &str, args: &[&str], val: &str) -> Result<(), CommandError> {
            self.0.push(format!("{}:{}: {}", name, args.join(":"), val));
            Ok(())
        }
    }

    #[test]
    fn test_get_var_all() {
        let mut devs = vec![
            include_bytes!("../../../libstorage/test/gpt_test_1.bin").as_slice().into(),
            include_bytes!("../../../libstorage/test/gpt_test_2.bin").as_slice().into(),
        ];
        let mut dl_buffers = vec![vec![0u8; 128 * 1024]; 1];
        let (mut blks, mut dl_buffers) = create_shared_resource(&mut devs, &mut dl_buffers);
        let shared_resource = GblFbResource::new(&mut blks[..], &mut dl_buffers[..]);
        sync_gpt_all(&shared_resource);
        let task_executor = NoopTaskExecutor {};
        let mut gbl_fb = GblFastboot::new(&task_executor, &shared_resource);

        let mut utils: TestFastbootUtils = Default::default();
        let mut logger = TestVarSender(vec![]);
        block_on(gbl_fb.get_var_all(&mut logger, &mut utils)).unwrap();
        assert_eq!(
            logger.0,
            [
                "version-bootloader:: 1.0",
                "max-fetch-size:: 0xffffffffffffffff",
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

    /// A helper for fetching partition from a `GblFastboot`
    fn fetch(
        fb: &mut TestGblFastboot,
        part: String,
        off: u64,
        size: u64,
    ) -> Result<Vec<u8>, CommandError> {
        // Forces upload in two batches for testing.
        let download_buffer = vec![0u8; core::cmp::max(1, usize::try_from(size).unwrap() / 2usize)];
        let mut utils: TestFastbootUtils = Default::default();
        let mut upload_out = vec![0u8; usize::try_from(size).unwrap()];
        let test_uploader = TestUploadBuilder(&mut upload_out[..]);
        block_on(fb.fetch(part.as_str(), off, size, test_uploader, &mut utils))?;
        Ok(upload_out)
    }

    #[test]
    fn test_fetch_invalid_partition_arg() {
        let mut devs = vec![
            include_bytes!("../../../libstorage/test/gpt_test_1.bin").as_slice().into(),
            include_bytes!("../../../libstorage/test/gpt_test_2.bin").as_slice().into(),
            include_bytes!("../../../libstorage/test/gpt_test_2.bin").as_slice().into(),
        ];
        let mut dl_buffers = vec![vec![0u8; 128 * 1024]; 1];
        let (mut blks, mut dl_buffers) = create_shared_resource(&mut devs, &mut dl_buffers);
        let shared_resource = GblFbResource::new(&mut blks[..], &mut dl_buffers[..]);
        sync_gpt_all(&shared_resource);
        let task_executor = NoopTaskExecutor {};
        let mut gbl_fb = GblFastboot::new(&task_executor, &shared_resource);

        // Missing mandatory block device ID for raw block partition.
        assert!(fetch(&mut gbl_fb, "::0:0".into(), 0, 0).is_err());
        // GPT partition does not exist.
        assert!(fetch(&mut gbl_fb, "non:::".into(), 0, 0).is_err());
        // GPT Partition is not unique.
        assert!(fetch(&mut gbl_fb, "vendor_boot_a:::".into(), 0, 0).is_err());
        // Offset overflows.
        assert!(fetch(&mut gbl_fb, "boot_a::0x2001:".into(), 0, 1).is_err());
        assert!(fetch(&mut gbl_fb, "boot_a".into(), 0x2000, 1).is_err());
        // Size overflows.
        assert!(fetch(&mut gbl_fb, "boot_a:::0x2001".into(), 0, 0).is_err());
        assert!(fetch(&mut gbl_fb, "boot_a".into(), 0, 0x2001).is_err());
    }

    /// A helper for testing raw block upload. It verifies that data read from block device
    /// `blk_id` in range [`off`, `off`+`size`) is the same as `disk[off..][..size]`
    fn check_blk_upload(fb: &mut TestGblFastboot, blk_id: u64, off: u64, size: u64, disk: &[u8]) {
        let expected = disk[off.try_into().unwrap()..][..size.try_into().unwrap()].to_vec();
        // offset/size as part of the partition string.
        let part = format!(":{:#x}:{:#x}:{:#x}", blk_id, off, size);
        assert_eq!(fetch(fb, part, 0, size).unwrap(), expected);
        // offset/size as separate fetch arguments.
        let part = format!(":{:#x}", blk_id);
        assert_eq!(fetch(fb, part, off, size).unwrap(), expected);
    }

    #[test]
    fn test_fetch_raw_block() {
        let disk_0 = include_bytes!("../../../libstorage/test/gpt_test_1.bin");
        let disk_1 = include_bytes!("../../../libstorage/test/gpt_test_2.bin");
        let mut devs = vec![disk_0.as_slice().into(), disk_1.as_slice().into()];
        let mut dl_buffers = vec![vec![0u8; 128 * 1024]; 1];
        let (mut blks, mut dl_buffers) = create_shared_resource(&mut devs, &mut dl_buffers);
        let shared_resource = GblFbResource::new(&mut blks[..], &mut dl_buffers[..]);
        sync_gpt_all(&shared_resource);
        let task_executor = NoopTaskExecutor {};
        let mut gbl_fb = GblFastboot::new(&task_executor, &shared_resource);

        let off = 512;
        let size = 512;
        check_blk_upload(&mut gbl_fb, 0, off, size, disk_0);
        check_blk_upload(&mut gbl_fb, 1, off, size, disk_1);
    }

    /// A helper for testing uploading GPT partition. It verifies that data read from GPT partition
    /// `part` at disk `blk_id` in range [`off`, `off`+`size`) is the same as
    /// `partition_data[off..][..size]`.
    fn check_gpt_upload(
        fb: &mut TestGblFastboot,
        part: &str,
        off: u64,
        size: u64,
        blk_id: Option<u64>,
        partition_data: &[u8],
    ) {
        let expected =
            partition_data[off.try_into().unwrap()..][..size.try_into().unwrap()].to_vec();
        let blk_id = blk_id.map_or("".to_string(), |v| format!("{:#x}", v));
        // offset/size as part of the partition string.
        let gpt_part = format!("{}:{}:{:#x}:{:#x}", part, blk_id, off, size);
        assert_eq!(fetch(fb, gpt_part, 0, size).unwrap(), expected);
        // offset/size as separate fetch arguments.
        let gpt_part = format!("{}:{}", part, blk_id);
        assert_eq!(fetch(fb, gpt_part, off, size).unwrap(), expected);
    }

    #[test]
    fn test_fetch_gpt_partition() {
        let mut devs = vec![
            include_bytes!("../../../libstorage/test/gpt_test_1.bin").as_slice().into(),
            include_bytes!("../../../libstorage/test/gpt_test_2.bin").as_slice().into(),
        ];
        let mut dl_buffers = vec![vec![0u8; 128 * 1024]; 1];
        let (mut blks, mut dl_buffers) = create_shared_resource(&mut devs, &mut dl_buffers);
        let shared_resource = GblFbResource::new(&mut blks[..], &mut dl_buffers[..]);
        sync_gpt_all(&shared_resource);
        let task_executor = NoopTaskExecutor {};
        let mut gbl_fb = GblFastboot::new(&task_executor, &shared_resource);

        let expect_boot_a = include_bytes!("../../../libstorage/test/boot_a.bin");
        let expect_boot_b = include_bytes!("../../../libstorage/test/boot_b.bin");
        let expect_vendor_boot_a = include_bytes!("../../../libstorage/test/vendor_boot_a.bin");
        let expect_vendor_boot_b = include_bytes!("../../../libstorage/test/vendor_boot_b.bin");

        let size = 512;
        let off = 512;

        check_gpt_upload(&mut gbl_fb, "boot_a", off, size, Some(0), expect_boot_a);
        check_gpt_upload(&mut gbl_fb, "boot_b", off, size, Some(0), expect_boot_b);
        check_gpt_upload(&mut gbl_fb, "vendor_boot_a", off, size, Some(1), expect_vendor_boot_a);
        check_gpt_upload(&mut gbl_fb, "vendor_boot_b", off, size, Some(1), expect_vendor_boot_b);

        // No block device id
        check_gpt_upload(&mut gbl_fb, "boot_a", off, size, None, expect_boot_a);
        check_gpt_upload(&mut gbl_fb, "boot_b", off, size, None, expect_boot_b);
        check_gpt_upload(&mut gbl_fb, "vendor_boot_a", off, size, None, expect_vendor_boot_a);
        check_gpt_upload(&mut gbl_fb, "vendor_boot_b", off, size, None, expect_vendor_boot_b);
    }

    /// A helper for testing GPT partition flashing.
    fn check_flash_part(fb: &mut TestGblFastboot, part: &str, expected: &[u8]) {
        // Prepare a download buffer.
        let dl_size = expected.len();
        let download = expected.to_vec();
        let mut utils: TestFastbootUtils = Default::default();
        set_download(fb, &download[..], &mut utils);
        block_on(fb.flash(part, &mut utils)).unwrap();
        assert_eq!(fetch(fb, part.into(), 0, dl_size.try_into().unwrap()).unwrap(), download);

        // Also flashes bit-wise reversed version in case the initial content is the same.
        let download = expected.iter().map(|v| !(*v)).collect::<Vec<_>>();
        set_download(fb, &download[..], &mut utils);
        block_on(fb.flash(part, &mut utils)).unwrap();
        assert_eq!(fetch(fb, part.into(), 0, dl_size.try_into().unwrap()).unwrap(), download);
    }

    #[test]
    fn test_flash_partition() {
        let disk_0 = include_bytes!("../../../libstorage/test/gpt_test_1.bin");
        let disk_1 = include_bytes!("../../../libstorage/test/gpt_test_2.bin");
        let mut devs = vec![disk_0.as_slice().into(), disk_1.as_slice().into()];
        let mut dl_buffers = vec![vec![0u8; 128 * 1024]; 1];
        let (mut blks, mut dl_buffers) = create_shared_resource(&mut devs, &mut dl_buffers);
        let shared_resource = GblFbResource::new(&mut blks[..], &mut dl_buffers[..]);
        sync_gpt_all(&shared_resource);
        let task_executor = NoopTaskExecutor {};
        let mut gbl_fb = GblFastboot::new(&task_executor, &shared_resource);

        let expect_boot_a = include_bytes!("../../../libstorage/test/boot_a.bin");
        let expect_boot_b = include_bytes!("../../../libstorage/test/boot_b.bin");
        check_flash_part(&mut gbl_fb, "boot_a", expect_boot_a);
        check_flash_part(&mut gbl_fb, "boot_b", expect_boot_b);
        check_flash_part(&mut gbl_fb, ":0", disk_0);
        check_flash_part(&mut gbl_fb, ":1", disk_1);

        // Partital flash
        let off = 0x200;
        let size = 1024;
        check_flash_part(&mut gbl_fb, "boot_a::200", &expect_boot_a[off..size]);
        check_flash_part(&mut gbl_fb, "boot_b::200", &expect_boot_b[off..size]);
        check_flash_part(&mut gbl_fb, ":0:200", &disk_0[off..size]);
        check_flash_part(&mut gbl_fb, ":1:200", &disk_1[off..size]);
    }

    #[test]
    fn test_flash_partition_sparse() {
        let raw = include_bytes!("../../testdata/sparse_test_raw.bin");
        let sparse = include_bytes!("../../testdata/sparse_test.bin");
        let mut devs = vec![TestBlockDeviceBuilder::new().set_size(raw.len()).build()];
        let mut dl_buffers = vec![vec![0u8; 128 * 1024]; 1];
        let (mut blks, mut dl_buffers) = create_shared_resource(&mut devs, &mut dl_buffers);
        let shared_resource = GblFbResource::new(&mut blks[..], &mut dl_buffers[..]);
        let task_executor = NoopTaskExecutor {};
        let mut gbl_fb = GblFastboot::new(&task_executor, &shared_resource);

        let download = sparse.to_vec();
        let mut utils: TestFastbootUtils = Default::default();
        set_download(&mut gbl_fb, &download[..], &mut utils);
        block_on(gbl_fb.flash(":0", &mut utils)).unwrap();
        assert_eq!(fetch(&mut gbl_fb, ":0".into(), 0, raw.len().try_into().unwrap()).unwrap(), raw);
    }
}
