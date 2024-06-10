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

use crate::{
    alignment_scratch_size,
    gpt::{check_gpt_rw_params, gpt_sync},
    is_aligned, is_buffer_aligned, required_scratch_size, split_scratch, BlockInfo, BlockIo,
    BlockIoError, Partition, PartitionIterator, Result, StorageError,
};
use core::{
    cmp::{max, min},
    marker::PhantomData,
    mem::swap,
};
use safemath::SafeNum;

/// `IoStatus` represents the status of a non-blocking IO.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum IoStatus {
    /// The IO request is aborted due to error or user request.
    Aborted,
    /// The IO request is completed.
    Completed,
    /// The IO request is still pending.
    Pending,
    /// The IO request doesn't exist.
    NotFound,
}

/// `NonBlockingBlockIo` provides interfaces for performing non-blocking read/write.
///
/// # Safety
///
/// * Implementation must guarantee that `Self::check_status(buffer)` returns `IoStatus::Pending`
///   if and only if it is retaining `buffer`. Once the implementation stops returning
///   `IoStatus::Pending` for a buffer, it must not retain the buffer again until a new read/write
///   request using the buffer is made.
/// * The buffer pointer passed to `Self::check_status(buffer)` should only be used as a key value
///   for looking up previously made read/write IO requests being tracked. Implementation should not
///   attempt to derefernce it without confirming that the corresponding IO exists. If caller passes
///   an invalid buffer pointer, implementation should be able to safely return
///   `IoStatus::NotFound`.
/// * If `Self::write_blocks()`/`Self::read_blocks()` returns error, the input buffer must not be
///   retained.
pub unsafe trait NonBlockingBlockIo {
    /// Returns the `BlockInfo` for this block device.
    fn info(&mut self) -> BlockInfo;

    /// Perform non-blocking writes of data to the block device.
    ///
    /// # Args
    ///
    /// * `blk_offset`: Offset in number of blocks.
    /// * `buffer`: Pointer to the data buffer.
    ///
    /// # Returns
    ///
    /// * Returns Ok(()) if the IO request is accepted.
    /// * Returns Err(BlockIoError::MediaBusy) if the device is busy and the caller should try
    ////  again later.
    /// * Returns Err(BlockIoError::Others()) for other errors.
    ///
    /// # Safety
    ///
    /// * Caller must ensure that `buffer` points to a valid buffer.
    /// * If the method returns Ok(()), caller must ensure that `buffer` remains valid and has no
    ///   other references until `Self::check_status(buffer)` no longer returns
    ///   `IoStatus::Pending`.
    unsafe fn write_blocks(
        &mut self,
        blk_offset: u64,
        buffer: *mut [u8],
    ) -> core::result::Result<(), BlockIoError>;

    /// Perform non-blocking read of data from the block device.
    ///
    /// # Args
    ///
    /// * `blk_offset`: Offset in number of blocks.
    /// * `buffer`: Pointer to the output buffer.
    ///
    /// # Returns
    ///
    /// * Returns Ok(()) if the IO request is accepted.
    /// * Returns Err(BlockIoError::MediaBusy) if the device is busy and the caller should try again
    ///   later.
    /// * Returns Err(BlockIoError::Others()) for other errors.
    ///
    /// # Safety
    ///
    /// * Caller must ensure that `buffer` points to a valid buffer.
    /// * If the method returns Ok(()), caller must ensure that `buffer` remains valid and has no
    ///   other references until `Self::check_status(buffer)` no longer returns
    ///   `IoStatus::Pending`.
    unsafe fn read_blocks(
        &mut self,
        blk_offset: u64,
        buffer: *mut [u8],
    ) -> core::result::Result<(), BlockIoError>;

    /// Checks the status of the non-blocking read/write associated with the given buffer.
    ///
    /// # Args
    ///
    /// * `buf`: The buffer previously passed to `read_blocks()` / `write_blocks()`.
    ///
    /// # Returns
    ///
    /// * Returns `IoStatus::NotFound` if the request is not found.
    /// * Returns `IoStatus::Pending` if the request is still pending.
    /// * Returns `IoStatus::Completed` if the request has been completed successfully.
    ///   Implementation can stop tracking the request and should return `IoStatus::NotFound` on
    ///   subsequent queries until a new read/write request is made with the same buffer.
    /// * Returns `IoStatus::Aborted` if the request is aborted, due to error or caller invoking
    ///   `Self::abort()`. Implementation can stop tracking the request and should return
    ///   `IoStatus::NotFound` on subsequent queries until a new read/write request is made with
    ///   the same buffer.
    fn check_status(&mut self, buf: *mut [u8]) -> IoStatus;

    /// Aborts pending non-blocking IO requests.
    ///
    /// For currently pending requests, `Self::check_status(buf)` should eventually return
    /// `IoStatus::Aborted` at some point in the future. For already completed requests,
    /// `Self::check_status(buf)` should continue to return `IoStatus::Completed`.
    fn abort(&mut self) -> core::result::Result<(), BlockIoError>;
}

// Implements the blocking version `BlockIo` for a `&mut dyn NonBlockingBlockIo`
impl BlockIo for &mut dyn NonBlockingBlockIo {
    fn info(&mut self) -> BlockInfo {
        (*self).info()
    }

    fn read_blocks(
        &mut self,
        blk_offset: u64,
        out: &mut [u8],
    ) -> core::result::Result<(), BlockIoError> {
        let ptr = out as *mut [u8];
        // SAFETY:
        // * This function blocks until the non-blocking IO is no longer pending.
        // * Buffer by `ptr` is not used elsewhere.
        unsafe { (*self).read_blocks(blk_offset, ptr)? };
        loop {
            match self.check_status(ptr) {
                IoStatus::Pending => {}
                IoStatus::Completed => return Ok(()),
                IoStatus::Aborted => return Err(BlockIoError::Others(Some("Read aborted"))),
                IoStatus::NotFound => panic!("Unexpected IoStatus::NotFound"),
            }
        }
    }

    fn write_blocks(
        &mut self,
        blk_offset: u64,
        data: &mut [u8],
    ) -> core::result::Result<(), BlockIoError> {
        let ptr = data as *mut [u8];
        // SAFETY:
        // * This function blocks until the non-blocking IO is no longer pending.
        // * Buffer by `ptr` is not used elsewhere.
        unsafe { (*self).write_blocks(blk_offset, ptr)? };
        loop {
            match self.check_status(ptr) {
                IoStatus::Pending => {}
                IoStatus::Completed => return Ok(()),
                IoStatus::Aborted => return Err(BlockIoError::Others(Some("write aborted"))),
                IoStatus::NotFound => panic!("Unexpected IoStatus::NotFound"),
            }
        }
    }
}

/// `BlockDeviceIo` represents either a `BlockIo` or `NonBlockingBlockIo`.
pub enum BlockDeviceIo<'a> {
    Blocking(&'a mut dyn BlockIo),
    NonBlocking(&'a mut dyn NonBlockingBlockIo),
}

impl<'a> From<&'a mut dyn BlockIo> for BlockDeviceIo<'a> {
    fn from(val: &'a mut dyn BlockIo) -> Self {
        Self::Blocking(val)
    }
}

impl<'a> From<&'a mut dyn NonBlockingBlockIo> for BlockDeviceIo<'a> {
    fn from(val: &'a mut dyn NonBlockingBlockIo) -> Self {
        Self::NonBlocking(val)
    }
}

impl<'a> BlockDeviceIo<'a> {
    /// Casts to a `BlockIo` trait object.
    fn as_block_io(&mut self) -> &mut dyn BlockIo {
        match self {
            Self::Blocking(v) => *v,
            Self::NonBlocking(v) => v,
        }
    }

    /// Creates a sub-instance that borrows internal fields.
    ///
    /// This creates an instance where its lifetime parameter 'a is coerced to the life time of the
    /// current object. This will be used for creating a local instance for blocking operation.
    fn scoped_instance(&mut self) -> BlockDeviceIo {
        match self {
            Self::Blocking(v) => BlockDeviceIo::Blocking(*v),
            Self::NonBlocking(v) => BlockDeviceIo::NonBlocking(*v),
        }
    }
}

/// `IoBufferState` wraps a raw buffer and keeps track of its use state in non-blocking IO.
#[derive(Debug)]
enum IoBufferState<'a> {
    Ready(&'a mut [u8], IoStatus),
    // (Original buffer &mut [u8], subslice pointer passed to non-blocking IO, phantom)
    Pending(*mut [u8], *mut [u8], PhantomData<&'a mut [u8]>),
}

/// `IoBuffer` wraps a `IoBufferState` and implements `Drop` to check that the buffer is not
/// pending when going out of scope.
#[derive(Debug)]
struct IoBuffer<'a>(IoBufferState<'a>);

impl Drop for IoBuffer<'_> {
    fn drop(&mut self) {
        // Panics if an `IoBuffer` goes out of scope in a pending state.
        // This is merely used for safety reasoning in `read_io_buffer()`/`write_io_buffer()` and
        // should not be triggered if implementation logic is incorrect. Specifically, `IoBuffer`
        // is only used internally in `BlockDeviceEx`. When `BlockDeviceEx` goes out of scope, it
        // performs abort() and sync() to make sure no buffer is pending.
        assert!(!self.is_pending());
    }
}

impl<'a> IoBuffer<'a> {
    /// Creates a new instance.
    fn new(buffer: &'a mut [u8]) -> Self {
        Self(IoBufferState::Ready(buffer, IoStatus::Completed))
    }

    /// Gets the cached status.
    ///
    /// To update the cached status, caller should call `Self::update()` first.
    fn status(&self) -> IoStatus {
        match self.0 {
            IoBufferState::Ready(_, status) => status,
            _ => IoStatus::Pending,
        }
    }

    /// Returns whether the buffer is pending in a non-blocking IO.
    ///
    /// The returned value is based on the cached status. To update the cached status, caller
    /// should call `Self::update()` first.
    fn is_pending(&self) -> bool {
        matches!(self.status(), IoStatus::Pending)
    }

    /// Returns whether the corresponding IO is aborted.
    ///
    /// The returned value is based on the cached status. To update the cached status, caller
    /// should call `Self::update()` first.
    fn is_aborted(&self) -> bool {
        matches!(self.status(), IoStatus::Aborted)
    }

    /// Reads data from the block device at offset `dst_off` to this buffer at offset `off`.
    fn read_blocks(
        &mut self,
        dst_off: u64,
        io: &mut dyn NonBlockingBlockIo,
        off: usize,
        sz: usize,
    ) -> Result<()> {
        match &mut self.0 {
            IoBufferState::Ready(b, _) => {
                let ptr = &mut b[off..][..sz] as *mut [u8];
                // SAFETY:
                // * `Self::0` is set to `IoBufferState::Pending` immediately after `read_blocks()`
                //   returns success. This makes sure that no safe code can use the buffer until
                //   it is set ready by `Self::update_status()` when status is no longer
                //   `IoStatus::Pending`.
                // * By safety requirement, if `read_blocks()` returns error, buffer is not
                //   retained.
                // * When going out of scope, `IoBuffer` checks whether the buffer is still
                //   pending and will panic if it is. Thus the buffer will remain valid with no
                //   other references during the non-blocking IO.
                unsafe { (*io).read_blocks(dst_off, ptr) }?;
                self.0 = IoBufferState::Pending(*b as _, ptr, PhantomData);
                Ok(())
            }
            _ => unreachable!(),
        }
    }

    /// Writes data from this buffer at offset `off` to the block device at offset `dst_off`.
    fn write_blocks(
        &mut self,
        dst_off: u64,
        io: &mut dyn NonBlockingBlockIo,
        off: usize,
        sz: usize,
    ) -> Result<()> {
        match &mut self.0 {
            IoBufferState::Ready(b, _) => {
                let ptr = &mut b[off..][..sz] as *mut [u8];
                // SAFETY:
                // * `Self::0` is set to `IoBufferState::Pending` immediately after
                //   `write_blocks()` returns success. This makes sure that no safe code can use
                //   the buffer until it is set ready by `Self::update_status()` when status is no
                //   longer `IoStatus::Pending`
                // * By safety requirement, if `write_blocks()` returns error, buffer is not
                //   retained.
                // * When going out of scope, `IoBuffer` checks whether the buffer is still
                //   pending and will panic if it is. Thus the buffer will remain valid with no
                //   other references during the non-blocking IO.
                unsafe { (*io).write_blocks(dst_off, ptr) }?;
                self.0 = IoBufferState::Pending(*b as _, ptr, PhantomData);
                Ok(())
            }
            _ => unreachable!(),
        }
    }

    /// Gets the buffer if not pending
    fn get(&mut self) -> &mut [u8] {
        match &mut self.0 {
            IoBufferState::Ready(buffer, _) => buffer,
            _ => unreachable!(),
        }
    }

    /// Updates the IO status
    fn update(&mut self, io: &mut dyn NonBlockingBlockIo) {
        match &mut self.0 {
            IoBufferState::Ready(_, _) => {}
            IoBufferState::Pending(buffer, ptr, _) => {
                match io.check_status(*ptr) {
                    IoStatus::NotFound => unreachable!(), // Logic error.
                    IoStatus::Pending => {}
                    v => {
                        // SAFETY:
                        // * `buffer` is a valid pointer as it came from
                        //   `IoBufferState::Ready(buffer, _)`
                        // * status is no longer pending, buffer is not retained any more.
                        self.0 = IoBufferState::Ready(unsafe { &mut **buffer }, v);
                    }
                }
            }
        }
    }

    /// Resets the `IoStatus` to `IoStatus::Completed`.
    ///
    /// Panics if buffer is pending.
    fn reset_status(&mut self) {
        match &mut self.0 {
            IoBufferState::Ready(_, v) => *v = IoStatus::Completed,
            _ => unreachable!(),
        }
    }

    /// Consumes and returns the raw buffer.
    fn take(mut self) -> &'a mut [u8] {
        match &mut self.0 {
            IoBufferState::Ready(buffer, _) => {
                // IoBuffer has a drop implementation, thus we can't move buffer out directly.
                // The solution is to swap with an empty slice, which is valid for any lifetime.
                let mut res = &mut [][..];
                swap(&mut res, buffer);
                res
            }
            _ => unreachable!(), // Logic error.
        }
    }
}

/// `WriteAlignedStep` represents the step for writing data from an aligned buffer.
///
/// # Algorithm
///
/// Partitions the input data into 3 parts:
///
/// |-----------------------|---------------|------------------------|
/// | Leading partial block | Center blocks | Trailing partial block |
/// |-----------------------|---------------|------------------------|
///
/// To write the data:
///
/// 1. If center blocks is not at an aligned address, rotate it to the start:
///    |---------------|------------------------|-----------------------|
///    | Center blocks | Trailing partial block | Leading partial block |
///    |---------------|------------------------|-----------------------|
/// 2. Write center blocks to the block device.
/// 3. Read the block containing "leading partial block" to a scratch buffer.
/// 4. Modify the scratch buffer with the input data.
/// 5. Write the modified data back to the block device.
/// 6. Read the block containing "trailing partial block" to a scratch buffer.
/// 7. Modify the scratch buffer with the input data.
/// 8. Write the modified data back to the block device.
/// 9. Restore the changes done by 1 if any.
#[derive(Default)]
enum WriteAlignedStep {
    #[default]
    RotateLeft,
    Center,
    LeadingPartialRead,
    LeadingPartialModify,
    LeadingPartialWrite,
    TrailingPartialRead,
    TrailingPartialModify,
    TrailingPartialWrite,
    RotateRight,
    Done,
}

/// `WriteStep` represents the step for writing data from an arbitrarily aligned buffer.
///
/// Partitioned the input buffer into two parts:
///
/// |------------------------|--------------|
/// | Leading unaligned part | Aligned part |
/// |------------------------|--------------|
///
/// To write data from it:
///
/// 1. Copy the "leading unaligned part" to a scratch buffer.
/// 2. Write the "aligned part" to the block device.
/// 3. Write the scratch buffer to the block device.
enum WriteStep {
    CopyUnalignedToScratch,
    Aligned(WriteAlignedStep),
    Unaligned(WriteAlignedStep),
    Done,
}

/// `ReadAlignedStep` represents the step for reading data to an aligned buffer.
///
/// # Algorithm
///
/// Partitions the output buffer into 3 parts:
///
/// |-----------------------|---------------|------------------------|
/// | Leading partial block | Center blocks | Trailing partial block |
/// |-----------------------|---------------|------------------------|
///
/// If center blocks is not at an aligned address, read according to the rotated layout:
///
/// |---------------|------------------------|-----------------------|
/// | Center blocks | Trailing partial block | Leading partial block |
/// |---------------|------------------------|-----------------------|
///
/// 1. Read center blocks to the output buffer.
/// 2. Read the block containing "leading partial block" to a scratch buffer.
/// 3. Copy the "leading partial block" from scratch to output buffer.
/// 4. Read the block containing "trailing partial block" to a scratch buffer.
/// 5. Copy the "trailing partial block" from scratch to output buffer.
/// 6. Rotate the "center blocks" to the correct position if using the rotated layout.
#[derive(Default)]
enum ReadAlignedStep {
    #[default]
    Center,
    LeadingPartialRead,
    LeadingPartialCopy,
    TrailingPartialRead,
    TrailingPartialCopy,
    Rotate,
    Done,
}

/// `ReadStep` represents the step for reading data to an arbitrarily aligned buffer.
///
/// Partitioned the out buffer into two parts:
///
/// |------------------------|--------------|
/// | Leading unaligned part | Aligned part |
/// |------------------------|--------------|
///
/// 1. Read the data for "aligned part" into the output buffer.
/// 2. Read the data for "leading unaligned part" into a scratch buffer.
/// 3. Copy the scratch buffer to the output buffer.
enum ReadStep {
    Aligned(ReadAlignedStep),
    Unaligned(ReadAlignedStep),
    CopyScratchToUnaligned,
    Done,
}

/// `IoState` represents the current state of a read/write IO task.
enum IoState {
    Write(WriteStep),
    Read(ReadStep),
    Aborted,
    Done,
}

/// `IoRangeInfo` stores ranges corresponding to "leading partial block", "center blocks", and
/// "trailing partial block" for a given read/write range.
#[derive(Debug)]
pub(crate) struct IoRangeInfo {
    rw_size: usize,
    blk_size: usize,
    // (blk offset, intra-block offset in bytes, size in bytes)
    // Note: Both intra-block offset and size are stored for convenience in case leading partial
    // block does not end at block boundary (i..e when total size is less than a block)
    leading_partial: (u64, usize, usize),
    // (blk offset, size in bytes)
    center_blocks: (u64, usize),
    // (blk offset, size in bytes)
    trailing_partial: (u64, usize),
}

impl IoRangeInfo {
    /// Derives the `IoRangeInfo` for the given read/write range.
    pub fn new(dst_offset: u64, rw_size: usize, blk_info: &BlockInfo) -> Result<Self> {
        let blk_size = blk_info.block_size;
        let offset = SafeNum::from(dst_offset);
        let end = offset + rw_size;
        if u64::try_from(end)? > blk_info.total_size()? {
            return Err(StorageError::OutOfRange);
        }

        // Center blocks range.
        let center_blocks_start: u64 = offset.round_up(blk_size).try_into()?;
        let center_blocks_end: u64 = end.round_down(blk_size).try_into()?;
        let center_blocks_sz: usize = (SafeNum::from(max(center_blocks_start, center_blocks_end))
            - center_blocks_start)
            .try_into()?;
        // Leading partial block range.
        let leading_partial_start: u64 = offset.round_down(blk_size).try_into()?;
        let leading_partial_sz: usize =
            (SafeNum::from(min(center_blocks_start, end.try_into()?)) - offset).try_into()?;
        // Trailing partial block range.
        let trailing_partial_sz: usize =
            (SafeNum::from(rw_size) - leading_partial_sz - center_blocks_sz).try_into()?;

        Ok(Self {
            rw_size,
            blk_size: blk_size.try_into()?,
            leading_partial: (
                leading_partial_start / blk_size,
                usize::try_from(dst_offset - leading_partial_start)?,
                leading_partial_sz,
            ),
            center_blocks: (center_blocks_start / blk_size, center_blocks_sz),
            trailing_partial: (center_blocks_end / blk_size, trailing_partial_sz),
        })
    }
}

/// Derives the `IoRangeInfo` corresponding to the unaligned and aligned part of a buffer.
fn derive_destination_info(
    blk_info: &BlockInfo,
    dst_offset: u64,
    rw_size: usize,
    buffer_addr: usize,
) -> Result<(IoRangeInfo, IoRangeInfo)> {
    let aligned_relative_offset =
        (SafeNum::from(buffer_addr).round_up(blk_info.alignment) - buffer_addr).try_into()?;
    let unaglined_len = min(aligned_relative_offset, rw_size);
    let algined_size = rw_size - unaglined_len;
    let aligned_abs_offset = (SafeNum::from(dst_offset) + aligned_relative_offset).try_into()?;
    Ok((
        IoRangeInfo::new(dst_offset, unaglined_len, blk_info)?,
        IoRangeInfo::new(aligned_abs_offset, algined_size, blk_info)?,
    ))
}

/// `IoContext` contains state information about the current read/write IO in progress.
struct IoContext<'b> {
    buffer: IoBuffer<'b>,
    buffer_offset: usize,         // offset into `buffer` for read/write
    buffer_aligned_offset: usize, // The offset to the next aligned address after `buffer_offset`,
    unaligned_io_range_info: IoRangeInfo,
    aligned_io_range_info: IoRangeInfo,
    state: IoState,
}

impl<'b> IoContext<'b> {
    /// Creates a new instance for read.
    fn new_read(
        blk_info: &BlockInfo,
        dst_offset: u64,
        rw_size: usize,
        io_buffer: &mut Option<&'b mut [u8]>,
        offset: usize,
    ) -> Result<Self> {
        let end = (SafeNum::from(offset) + rw_size).try_into()?;
        let buffer = io_buffer.as_mut().ok_or(StorageError::InvalidInput)?;
        let buffer = buffer.get_mut(offset..end).ok_or(StorageError::InvalidInput)?;
        let (unaligned_io_range_info, aligned_io_range_info) =
            derive_destination_info(blk_info, dst_offset, rw_size, buffer.as_ptr() as _)?;
        Ok(IoContext {
            buffer: IoBuffer::new(io_buffer.take().unwrap()),
            buffer_offset: offset,
            buffer_aligned_offset: offset + unaligned_io_range_info.rw_size,
            unaligned_io_range_info,
            aligned_io_range_info,
            state: IoState::Read(ReadStep::Aligned(Default::default())),
        })
    }

    /// Creates a new instance for write.
    fn new_write(
        blk_info: &BlockInfo,
        dst_offset: u64,
        rw_size: usize,
        io_buffer: &mut Option<&'b mut [u8]>,
        offset: usize,
    ) -> Result<Self> {
        let mut res = Self::new_read(blk_info, dst_offset, rw_size, io_buffer, offset)?;
        res.state = IoState::Write(WriteStep::CopyUnalignedToScratch);
        Ok(res)
    }
}

/// Rotates a buffer to the left by the size of leading partial block.
///
/// This moves center blocks to the beginning of the buffer.
///
/// Since we have a `block_scratch` buffer, we can use memory copy to do the rotation instead of
/// using `slice::rotate`, which should give better performance.
fn rotate_left_by_leading_partial_sz(
    io_range_info: &IoRangeInfo,
    buffer: &mut [u8],
    block_scratch: &mut [u8],
) {
    let (_, _, leading_sz) = io_range_info.leading_partial;
    if leading_sz == 0 {
        return;
    }
    let buffer_len = buffer.len();
    block_scratch[..leading_sz].clone_from_slice(&buffer[..leading_sz]);
    buffer.copy_within(leading_sz.., 0);
    buffer[buffer_len.checked_sub(leading_sz).unwrap()..]
        .clone_from_slice(&block_scratch[..leading_sz])
}

/// Rotates a buffer to the right by the size of leading partial block.
///
/// This restores the changes made by `rotate_left_by_leading_partial_sz`.
fn rotate_right_by_leading_partial_sz(
    io_range_info: &IoRangeInfo,
    buffer: &mut [u8],
    block_scratch: &mut [u8],
) {
    let (_, _, leading_sz) = io_range_info.leading_partial;
    if leading_sz == 0 {
        return;
    }
    let buffer_len = buffer.len();
    let start = buffer_len.checked_sub(leading_sz).unwrap();
    block_scratch[..leading_sz].clone_from_slice(&buffer[start..]);
    buffer.copy_within(0..start, leading_sz);
    buffer[..leading_sz].clone_from_slice(&block_scratch[..leading_sz])
}

/// A helper that performs the next step of write.
///
/// Returns true if done.
fn write_next(
    io: &mut BlockDeviceIo,
    io_range_info: &IoRangeInfo,
    step: &mut WriteAlignedStep,
    io_buffer: &mut IoBuffer,
    offset: usize,
    block_scratch: &mut IoBuffer,
) -> Result<bool> {
    if io_range_info.rw_size == 0 {
        *step = WriteAlignedStep::Done;
        return Ok(true);
    }

    let (center_blk, center_sz) = io_range_info.center_blocks;
    let (leading_blk, leading_off, leading_sz) = io_range_info.leading_partial;
    let (trailing_blk, trailing_sz) = io_range_info.trailing_partial;
    let scratch = block_scratch.get();
    let buffer = &mut io_buffer.get()[offset..][..io_range_info.rw_size];
    // If data for center blocks is not at an aligned address, rotation is needed.
    let rotate_needed = (leading_sz % usize::try_from(io.as_block_io().alignment()).unwrap()) != 0;
    match step {
        WriteAlignedStep::RotateLeft => {
            rotate_needed
                .then(|| rotate_left_by_leading_partial_sz(io_range_info, buffer, scratch));
            *step = WriteAlignedStep::Center;
        }
        WriteAlignedStep::Center => match center_sz {
            0 => *step = WriteAlignedStep::LeadingPartialRead,
            _ => {
                let off = match rotate_needed {
                    true => offset,
                    _ => offset + leading_sz,
                };
                write_io_buffer(io, center_blk, io_buffer, off, center_sz)?;
                *step = WriteAlignedStep::LeadingPartialRead;
            }
        },
        WriteAlignedStep::LeadingPartialRead => match leading_sz {
            0 => *step = WriteAlignedStep::TrailingPartialRead,
            _ => {
                read_io_buffer(io, leading_blk, block_scratch, 0, io_range_info.blk_size)?;
                *step = WriteAlignedStep::LeadingPartialModify;
            }
        },
        WriteAlignedStep::LeadingPartialModify => {
            scratch[leading_off..][..leading_sz].clone_from_slice(match rotate_needed {
                true => &buffer[buffer.len() - leading_sz..],
                _ => &buffer[..leading_sz],
            });
            *step = WriteAlignedStep::LeadingPartialWrite;
        }
        WriteAlignedStep::LeadingPartialWrite => {
            write_io_buffer(io, leading_blk, block_scratch, 0, io_range_info.blk_size)?;
            *step = WriteAlignedStep::TrailingPartialRead;
        }
        WriteAlignedStep::TrailingPartialRead => match trailing_sz {
            0 => *step = WriteAlignedStep::RotateRight,
            _ => {
                read_io_buffer(io, trailing_blk, block_scratch, 0, io_range_info.blk_size)?;
                *step = WriteAlignedStep::TrailingPartialModify;
            }
        },
        WriteAlignedStep::TrailingPartialModify => {
            scratch[..trailing_sz].clone_from_slice(match rotate_needed {
                true => &buffer[center_sz..][..trailing_sz],
                _ => &buffer[buffer.len() - trailing_sz..],
            });
            *step = WriteAlignedStep::TrailingPartialWrite;
        }
        WriteAlignedStep::TrailingPartialWrite => {
            write_io_buffer(io, trailing_blk, block_scratch, 0, io_range_info.blk_size)?;
            *step = WriteAlignedStep::RotateRight;
        }
        WriteAlignedStep::RotateRight => {
            rotate_needed
                .then(|| rotate_right_by_leading_partial_sz(io_range_info, buffer, scratch));
            *step = WriteAlignedStep::Done;
        }
        WriteAlignedStep::Done => return Ok(true),
    }
    Ok(false)
}

/// A helper function that performs the next step of read.
///
/// Return true if done.
fn read_next(
    io: &mut BlockDeviceIo,
    io_range_info: &IoRangeInfo,
    step: &mut ReadAlignedStep,
    io_buffer: &mut IoBuffer,
    offset: usize,
    block_scratch: &mut IoBuffer,
) -> Result<bool> {
    if io_range_info.rw_size == 0 {
        *step = ReadAlignedStep::Done;
        return Ok(true);
    }

    let (center_blk, center_sz) = io_range_info.center_blocks;
    let (leading_blk, leading_off, leading_sz) = io_range_info.leading_partial;
    let (trailing_blk, trailing_sz) = io_range_info.trailing_partial;
    let scratch = block_scratch.get();
    let buffer = &mut io_buffer.get()[offset..][..io_range_info.rw_size];
    // If buffer for reading center blocks is not at an aligned address, rotation is needed.
    let rotate_needed = (leading_sz % usize::try_from(io.as_block_io().alignment()).unwrap()) != 0;
    match step {
        ReadAlignedStep::Center => {
            match center_sz {
                0 => Ok(()),
                _ => {
                    let off = match rotate_needed {
                        true => offset,
                        _ => offset + leading_sz,
                    };
                    read_io_buffer(io, center_blk, io_buffer, off, center_sz)
                }
            }?;
            *step = ReadAlignedStep::LeadingPartialRead;
        }
        ReadAlignedStep::LeadingPartialRead => match leading_sz {
            0 => *step = ReadAlignedStep::TrailingPartialRead,
            _ => {
                read_io_buffer(io, leading_blk, block_scratch, 0, io_range_info.blk_size)?;
                *step = ReadAlignedStep::LeadingPartialCopy;
            }
        },
        ReadAlignedStep::LeadingPartialCopy => {
            match rotate_needed {
                true => &mut buffer[center_sz..][trailing_sz..],
                _ => &mut buffer[..leading_sz],
            }
            .clone_from_slice(&scratch[leading_off..][..leading_sz]);
            *step = ReadAlignedStep::TrailingPartialRead;
        }
        ReadAlignedStep::TrailingPartialRead => match trailing_sz {
            0 => *step = ReadAlignedStep::Rotate,
            _ => {
                read_io_buffer(io, trailing_blk, block_scratch, 0, io_range_info.blk_size)?;
                *step = ReadAlignedStep::TrailingPartialCopy;
            }
        },
        ReadAlignedStep::TrailingPartialCopy => {
            match rotate_needed {
                true => &mut buffer[center_sz..][..trailing_sz],
                _ => &mut buffer[leading_sz..][center_sz..][..trailing_sz],
            }
            .clone_from_slice(&scratch[..trailing_sz]);
            *step = ReadAlignedStep::Rotate;
        }
        ReadAlignedStep::Rotate => {
            rotate_needed
                .then(|| rotate_right_by_leading_partial_sz(&io_range_info, buffer, scratch));
            *step = ReadAlignedStep::Done;
        }
        ReadAlignedStep::Done => return Ok(true),
    }
    Ok(false)
}

/// `Transaction` tracks the non-blocking read/write IO request made by
/// `BlockDeviceEx::read_scoped()` and `BlockDeviceEx::write_scoped()`. It automatically performs
/// sync when going out of scope.
pub struct Transaction<'a, 'b> {
    dev: BlockDeviceEx<'a, 'a, 'a>,
    _phantom: PhantomData<&'b mut [u8]>,
}

impl Transaction<'_, '_> {
    /// Wait until the IO request is either completed/aborted and consume the transaction.
    pub fn sync(mut self) -> Result<()> {
        self.do_sync()
    }

    /// Helper method for performing the sync.
    fn do_sync(&mut self) -> Result<()> {
        match self.dev.sync()? {
            Some(true) => Ok(()),
            Some(false) => Err(StorageError::IoAborted),
            None => unreachable!(),
        }
    }
}

impl Drop for Transaction<'_, '_> {
    fn drop(&mut self) {
        // We expect caller to sync() themselves if they expect errors. If not the drop will
        // perform the sync but panics on error.
        self.do_sync().unwrap()
    }
}

/// `BlockDeviceEx` provides safe APIs for performing blocking/non-blocking read/write.
///
/// `'a`: Lifetime of the borrow to BlockIo / NonBlockingBlockIo,
/// `'b`: Lifetime of the externally borrowed scratch buffer.
/// `'c`: Lifetime of the external user buffers that will be passed to read/write APIs.
pub struct BlockDeviceEx<'a, 'b, 'c> {
    io: BlockDeviceIo<'a>,
    alignment_scratch: IoBuffer<'b>,
    block_scratch: IoBuffer<'b>,
    pub(crate) gpt_cache: &'b mut [u8],
    max_gpt_entries: u64,
    current_io: Option<IoContext<'c>>,
    user_abort: bool,
}

impl<'a, 'b, 'c> BlockDeviceEx<'a, 'b, 'c> {
    /// Creates a new instance.
    pub fn new(
        mut io: BlockDeviceIo<'a>,
        scratch: &'b mut [u8],
        max_gpt_entries: u64,
    ) -> Result<Self> {
        let block_io = io.as_block_io();
        if scratch.len() < required_scratch_size(block_io, max_gpt_entries)? {
            return Err(StorageError::ScratchTooSmall);
        }
        let (alignment, gpt_cache) = scratch.split_at_mut(alignment_scratch_size(block_io)?);
        let (alignment_scratch, block_scratch) = split_scratch(block_io, alignment)?;
        Ok(Self {
            io,
            alignment_scratch: IoBuffer::new(alignment_scratch),
            block_scratch: IoBuffer::new(block_scratch),
            gpt_cache,
            max_gpt_entries,
            current_io: None,
            user_abort: false,
        })
    }

    /// Returns the block size.
    pub fn block_size(&mut self) -> u64 {
        self.io.as_block_io().info().block_size
    }

    /// Returns the number of blocks.
    pub fn num_blocks(&mut self) -> u64 {
        self.io.as_block_io().info().num_blocks
    }

    /// Checks if any IO buffer is pending.
    pub fn is_io_pending(&self) -> bool {
        self.alignment_scratch.is_pending()
            || self.block_scratch.is_pending()
            || self.current_io.as_ref().map(|v| v.buffer.is_pending()).unwrap_or(false)
    }

    /// Updates the IO status for all IO buffers.
    fn update_status(&mut self) {
        let BlockDeviceIo::NonBlocking(ref mut io) = self.io else {
            assert!(!self.is_io_pending());
            return;
        };

        let Some(ctx) = self.current_io.as_mut() else {
            assert!(!self.is_io_pending());
            return;
        };

        self.alignment_scratch.update(*io);
        self.block_scratch.update(*io);
        ctx.buffer.update(*io);
    }

    /// Polls and updates IO status and makes further progress of the current read/write.
    fn do_poll(&mut self) -> Result<()> {
        if self.current_io.is_none() {
            return Ok(());
        }

        self.update_status();
        while !self.is_io_pending() {
            let aborted = self.user_abort || self.is_io_aborted();
            let ctx = self.current_io.as_mut().unwrap();
            match &mut ctx.state {
                IoState::Done | IoState::Aborted => break,
                _ if aborted => ctx.state = IoState::Aborted,
                IoState::Write(state) => {
                    match state {
                        WriteStep::CopyUnalignedToScratch => {
                            // Copy over the data from the unaligned part of the input buffer to
                            // `Self::alignment_scratch`.
                            let unaligned_len = ctx.unaligned_io_range_info.rw_size;
                            self.alignment_scratch.get()[..unaligned_len].clone_from_slice(
                                &ctx.buffer.get()[ctx.buffer_offset..][..unaligned_len],
                            );
                            *state = WriteStep::Aligned(Default::default());
                        }
                        WriteStep::Aligned(step) => {
                            if write_next(
                                &mut self.io,
                                &ctx.aligned_io_range_info,
                                step,
                                &mut ctx.buffer,
                                ctx.buffer_aligned_offset,
                                &mut self.block_scratch,
                            )? {
                                *state = WriteStep::Unaligned(Default::default())
                            }
                        }
                        WriteStep::Unaligned(step) => {
                            if write_next(
                                &mut self.io,
                                &ctx.unaligned_io_range_info,
                                step,
                                &mut self.alignment_scratch,
                                0,
                                &mut self.block_scratch,
                            )? {
                                *state = WriteStep::Done;
                            }
                        }
                        WriteStep::Done => ctx.state = IoState::Done,
                    }
                }
                IoState::Read(state) => {
                    match state {
                        ReadStep::Aligned(step) => {
                            if read_next(
                                &mut self.io,
                                &ctx.aligned_io_range_info,
                                step,
                                &mut ctx.buffer,
                                ctx.buffer_aligned_offset,
                                &mut self.block_scratch,
                            )? {
                                *state = ReadStep::Unaligned(Default::default());
                            }
                        }
                        ReadStep::Unaligned(step) => {
                            if read_next(
                                &mut self.io,
                                &ctx.unaligned_io_range_info,
                                step,
                                &mut self.alignment_scratch,
                                0,
                                &mut self.block_scratch,
                            )? {
                                *state = ReadStep::CopyScratchToUnaligned;
                            }
                        }
                        ReadStep::CopyScratchToUnaligned => {
                            // Copy over the data read to `Self::alignment_scratch` to the output
                            // buffer.
                            let unaligned_len = ctx.unaligned_io_range_info.rw_size;
                            ctx.buffer.get()[ctx.buffer_offset..][..unaligned_len]
                                .clone_from_slice(&self.alignment_scratch.get()[..unaligned_len]);
                            *state = ReadStep::Done;
                        }
                        ReadStep::Done => ctx.state = IoState::Done,
                    }
                }
            }

            self.update_status();
        }
        Ok(())
    }

    /// Polls and update IO status and makes further progress of the current read/write.
    pub fn poll(&mut self) -> Result<()> {
        match self.do_poll() {
            Err(StorageError::BlockIoError(BlockIoError::MediaBusy)) => Ok(()),
            v => v,
        }
    }

    /// Aborts the current IO.
    pub fn abort(&mut self) -> Result<()> {
        match &mut self.io {
            BlockDeviceIo::NonBlocking(io) => {
                self.user_abort = true;
                Ok(io.abort()?)
            }
            _ => Ok(()),
        }
    }

    /// Checks if any IO buffer is aborted.
    fn is_io_aborted(&self) -> bool {
        match self.current_io.as_ref() {
            Some(ctx) => {
                self.alignment_scratch.is_aborted()
                    || self.block_scratch.is_aborted()
                    || ctx.buffer.is_aborted()
            }
            _ => false,
        }
    }

    /// Waits until the IO is completed or aborted.
    ///
    /// Returns Ok(Some(true)) if the IO is completed.
    /// Returns Ok(Some(false)) if the IO is aborted.
    /// Returns None if there is no IO.
    pub fn sync(&mut self) -> Result<Option<bool>> {
        match self.current_io.as_mut() {
            None => Ok(None),
            Some(_) => loop {
                match self.current_io.as_mut().unwrap().state {
                    IoState::Done => return Ok(Some(true)),
                    IoState::Aborted => return Ok(Some(false)),
                    _ => {}
                }
                self.poll()?;
            },
        }
    }

    /// Checks whether an IO is currently in progress.
    pub fn is_busy(&self) -> bool {
        self.current_io.is_some()
    }

    /// Checks whether an IO is currently in progress.
    fn check_busy(&self) -> Result<()> {
        match self.is_busy() {
            true => Err(StorageError::NotReady),
            _ => Ok(()),
        }
    }

    /// Writes data from `buffer[offset..][..size]` to the block device at offset `dst_offset`.
    ///
    /// # Args
    ///
    /// * `dst_offset`: Destination offset to write in the block device.
    /// * `buffer`: On input, it must be a `Some(buffer)` that contains the data to write. On
    ///   success, the buffer will be taken and it will be set to `None`. On error, `buffer` will
    ///   remain the same so that caller can continue to access the buffer. When the IO completes
    ///   or aborts, caller can retrieve the buffer via `Self::take_io_buffer()`.
    /// * `offset`: Offset of the data to write in `buffer`.
    /// * `size`: Size of the data to write.
    pub fn write(
        &mut self,
        dst_offset: u64,
        buffer: &mut Option<&'c mut [u8]>,
        offset: usize,
        size: usize,
    ) -> Result<()> {
        self.check_busy()?;
        self.current_io = Some(IoContext::new_write(
            &self.io.as_block_io().info(),
            dst_offset,
            size,
            buffer,
            offset,
        )?);
        self.poll()?;
        Ok(())
    }

    /// Reads data from the block device at offset `dst_offset` into `buffer[offset..][..size]`.
    ///
    /// # Args
    ///
    /// * `dst_offset`: Destination offset to read from the block device.
    /// * `buffer`: On input, it must be a `Some(buffer)` that contains the output buffer. On
    ///   success, the buffer will be taken and it will be set to `None`. On error, `buffer` will
    ///   remain the same so that caller can continue to access the buffer. When the IO completes
    ///   or aborts, caller can retrieve the buffer via `Self::take_io_buffer()`.
    /// * `offset`: Offset of `buffer` to read to.
    /// * `size`: Size of the read.
    pub fn read(
        &mut self,
        dst_offset: u64,
        buffer: &mut Option<&'c mut [u8]>,
        offset: usize,
        size: usize,
    ) -> Result<()> {
        self.check_busy()?;
        self.current_io = Some(IoContext::new_read(
            &self.io.as_block_io().info(),
            dst_offset,
            size,
            buffer,
            offset,
        )?);
        self.poll()?;
        Ok(())
    }

    /// Resets buffer status.
    fn reset_status(&mut self) {
        self.alignment_scratch.reset_status();
        self.block_scratch.reset_status();
        self.user_abort = false;
    }

    /// Retrieves the IO buffer if it is completed/aborted.
    ///
    /// Returns Ok((buffer, true)) is IO is completed.
    /// Returns Ok((buffer ,false)) if IO is aborted.
    pub fn take_io_buffer(&mut self) -> Result<(&'c mut [u8], bool)> {
        match self.current_io.as_mut() {
            None => Err(StorageError::NotExist),
            Some(ctx) => match ctx.state {
                IoState::Done => {
                    self.reset_status();
                    Ok((self.current_io.take().unwrap().buffer.take(), true))
                }
                IoState::Aborted => {
                    self.reset_status();
                    Ok((self.current_io.take().unwrap().buffer.take(), false))
                }
                _ => Err(StorageError::NotReady),
            },
        }
    }

    /// Returns an instance that borrows the internal field.
    ///
    /// This creates an instance where its lifetime parameter 'a/'b/'c is coerced to the life time
    /// of the current object. This will be used for creating a local instance for blocking
    /// operation.
    fn scoped_instance(&mut self) -> Result<BlockDeviceEx> {
        self.check_busy()?;
        Ok(BlockDeviceEx {
            io: self.io.scoped_instance(),
            alignment_scratch: IoBuffer::new(self.alignment_scratch.get()),
            block_scratch: IoBuffer::new(self.block_scratch.get()),
            gpt_cache: self.gpt_cache,
            max_gpt_entries: self.max_gpt_entries,
            current_io: None,
            user_abort: false,
        })
    }

    /// Performs a non-blocking write and returns a `Transanction` object which automatically
    /// performs sync when going out of scope.
    pub fn write_scoped<'d, 'e: 'd>(
        &'d mut self,
        offset: u64,
        data: &'e mut [u8],
    ) -> Result<Transaction<'d, 'e>> {
        let mut dev = self.scoped_instance()?;
        let len = data.len();
        dev.write(offset, &mut Some(data), 0, len)?;
        Ok(Transaction { dev, _phantom: PhantomData })
    }

    /// Performs a non-blocking read and returns a `Transanction` object which automatically
    /// performs sync when going out of scope.
    pub fn read_scoped<'d, 'e: 'd>(
        &'d mut self,
        offset: u64,
        out: &'e mut [u8],
    ) -> Result<Transaction<'d, 'e>> {
        let mut dev = self.scoped_instance()?;
        let len = out.len();
        dev.read(offset, &mut Some(out), 0, len)?;
        Ok(Transaction { dev, _phantom: PhantomData })
    }

    /// Performs blocking write.
    pub fn write_blocking(&mut self, offset: u64, data: &mut [u8]) -> Result<()> {
        self.write_scoped(offset, data)?.sync()
    }

    /// Performs blocking read.
    pub fn read_blocking(&mut self, offset: u64, out: &mut [u8]) -> Result<()> {
        self.read_scoped(offset, out)?.sync()
    }

    /// Loads and syncs GPT on this block device.
    pub fn sync_gpt(&mut self) -> Result<()> {
        // Creates an instance without GPT. So that we can access a `BlockDeviceEx` instance and
        // `Self::gpt_cache` separately for GPT initialization.
        let mut raw = BlockDeviceEx {
            io: self.io.scoped_instance(),
            alignment_scratch: IoBuffer::new(self.alignment_scratch.get()),
            block_scratch: IoBuffer::new(self.block_scratch.get()),
            gpt_cache: &mut [],
            max_gpt_entries: 0,
            current_io: None,
            user_abort: false,
        };
        gpt_sync(&mut raw, self.gpt_cache, self.max_gpt_entries)
    }

    /// Performs non-blocking write to a GPT partition.
    pub fn write_partition(
        &mut self,
        part: &str,
        dst_offset: u64,
        buffer: &mut Option<&'c mut [u8]>,
        buffer_offset: usize,
        size: usize,
    ) -> Result<()> {
        let offset = check_gpt_rw_params(self.gpt_cache, part, dst_offset, size)?;
        self.write(offset, buffer, buffer_offset, size)
    }

    /// Performs non-blocking read from a GPT partition.
    pub fn read_partition(
        &mut self,
        part: &str,
        dst_offset: u64,
        buffer: &mut Option<&'c mut [u8]>,
        buffer_offset: usize,
        size: usize,
    ) -> Result<()> {
        let offset = check_gpt_rw_params(self.gpt_cache, part, dst_offset, size)?;
        self.read(offset, buffer, buffer_offset, size)
    }

    /// Performs blocking write to a GPT partition.
    pub fn write_partition_blocking(
        &mut self,
        part: &str,
        offset: u64,
        data: &mut [u8],
    ) -> Result<()> {
        let offset = check_gpt_rw_params(self.gpt_cache, part, offset, data.len())?;
        self.write_blocking(offset, data)
    }

    /// Performs blocking read from a GPT partition.
    pub fn read_partition_blocking(
        &mut self,
        part: &str,
        offset: u64,
        out: &mut [u8],
    ) -> Result<()> {
        let offset = check_gpt_rw_params(self.gpt_cache, part, offset, out.len())?;
        self.read_blocking(offset, out)
    }

    /// Returns an iterator to GPT partition entries.
    pub fn partition_iter(&mut self) -> PartitionIterator {
        PartitionIterator { gpt_buffer: self, idx: 0 }
    }

    /// Finds a GPT partition.
    pub fn find_partition(&mut self, part: &str) -> Result<Partition> {
        self.partition_iter()
            .find(|v| v.name().map(|v| v == part).unwrap_or(false))
            .ok_or(StorageError::NotExist)
    }
}

impl Drop for BlockDeviceEx<'_, '_, '_> {
    fn drop(&mut self) {
        self.abort().unwrap();
        self.sync().unwrap();
    }
}

/// A helper to write an IO buffer to the block device.
fn write_io_buffer(
    io: &mut BlockDeviceIo,
    blk_offset: u64,
    buffer: &mut IoBuffer,
    offset: usize,
    size: usize,
) -> Result<()> {
    let data = &mut buffer.get()[offset..][..size];
    assert!(is_buffer_aligned(data, io.as_block_io().alignment().into())?);
    assert!(is_aligned(size.into(), io.as_block_io().block_size().into())?);
    Ok(match io {
        BlockDeviceIo::Blocking(io) => io.write_blocks(blk_offset, data)?,
        BlockDeviceIo::NonBlocking(io) => buffer.write_blocks(blk_offset, *io, offset, size)?,
    })
}

/// A helper to read data from a block device to an IO buffer.
fn read_io_buffer(
    io: &mut BlockDeviceIo,
    blk_offset: u64,
    buffer: &mut IoBuffer,
    offset: usize,
    size: usize,
) -> Result<()> {
    let out = &mut buffer.get()[offset..][..size];
    assert!(is_buffer_aligned(out, io.as_block_io().alignment().into())?);
    assert!(is_aligned(size.into(), io.as_block_io().block_size().into())?);
    Ok(match io {
        BlockDeviceIo::Blocking(io) => io.read_blocks(blk_offset, out)?,
        BlockDeviceIo::NonBlocking(io) => buffer.read_blocks(blk_offset, *io, offset, size)?,
    })
}

#[cfg(test)]
mod test {
    use gbl_storage::BlockIoError;
    use gbl_storage_testlib::{TestBlockDeviceBuilder, TimestampPauser};

    #[test]
    fn test_read() {
        let mut blk = TestBlockDeviceBuilder::new()
            .set_alignment(1)
            .set_block_size(1)
            .set_data(&[1, 2, 3, 4])
            .build();
        let mut io_buffer = [1, 0, 0, 1];
        let mut to_write = Some(&mut io_buffer[..]);
        {
            let timestamp_pauser = TimestampPauser::new();
            let mut blk_ex = blk.as_block_device_ex();
            blk_ex.write(1, &mut to_write, 1, 2).unwrap();
            assert!(to_write.is_none());
            // Timestamp paused. IO not being processed.
            blk_ex.poll().unwrap();
            assert!(blk_ex.take_io_buffer().is_err());

            timestamp_pauser.resume();
            assert_eq!(blk_ex.sync().unwrap(), Some(true));
            blk_ex.poll().unwrap();
        }
        assert_eq!(blk.io.storage, [1, 0, 0, 4]);
    }

    #[test]
    fn test_write() {
        let mut blk = TestBlockDeviceBuilder::new()
            .set_alignment(1)
            .set_block_size(1)
            .set_data(&[1, 2, 3, 4])
            .build();
        let mut io_buffer = [1, 0, 0, 1];
        let mut to_read = Some(&mut io_buffer[..]);
        {
            let timestamp_pauser = TimestampPauser::new();
            let mut blk_ex = blk.as_block_device_ex();
            blk_ex.read(1, &mut to_read, 1, 2).unwrap();
            assert!(to_read.is_none());
            // Timestamp paused. IO not being processed.
            blk_ex.poll().unwrap();
            assert!(blk_ex.take_io_buffer().is_err());

            timestamp_pauser.resume();
            assert_eq!(blk_ex.sync().unwrap(), Some(true));
            blk_ex.poll();
        }
        assert_eq!(io_buffer, [1, 2, 3, 1]);
    }

    #[test]
    fn test_read_write_blocking() {
        let mut blk = TestBlockDeviceBuilder::new()
            .set_alignment(1)
            .set_block_size(1)
            .set_data(&[1, 2, 3, 4])
            .build();

        let mut io_buffer = [0u8; 2];
        blk.as_block_device_ex().read_blocking(1, &mut io_buffer[..]).unwrap();
        assert_eq!(io_buffer, [2, 3]);

        let mut io_buffer = [0u8; 2];
        blk.as_block_device_ex().write_blocking(1, &mut io_buffer[..]).unwrap();
        assert_eq!(blk.io.storage, [1, 0, 0, 4]);
    }

    #[test]
    fn test_abort_during_pending_io() {
        let mut blk = TestBlockDeviceBuilder::new()
            .set_alignment(1)
            .set_block_size(1)
            .set_data(&[1, 2, 3, 4])
            .build();
        let mut io_buffer = [1, 0, 0, 1];
        let mut to_write = Some(&mut io_buffer[..]);
        {
            let _timestamp_pauser = TimestampPauser::new();
            let mut blk_ex = blk.as_block_device_ex();
            blk_ex.write(1, &mut to_write, 1, 2).unwrap();
            assert!(blk_ex.is_io_pending());
            blk_ex.abort().unwrap();
            assert_eq!(blk_ex.sync().unwrap(), Some(false));
            assert!(!blk_ex.take_io_buffer().unwrap().1)
        }
        assert_eq!(blk.io.storage, [1, 2, 3, 4]);

        let mut to_read = Some(&mut io_buffer[..]);
        {
            let _timestamp_pauser = TimestampPauser::new();
            let mut blk_ex = blk.as_block_device_ex();
            blk_ex.read(1, &mut to_read, 1, 2).unwrap();
            assert!(blk_ex.is_io_pending());
            blk_ex.abort().unwrap();
            assert_eq!(blk_ex.sync().unwrap(), Some(false));
            assert!(!blk_ex.take_io_buffer().unwrap().1)
        }
        assert_eq!(io_buffer, [1, 0, 0, 1]);
    }

    #[test]
    fn test_abort_without_pending_io() {
        // Tests that user can abort the read/write even without any currently pending IO.
        let mut blk = TestBlockDeviceBuilder::new()
            .set_alignment(1)
            .set_block_size(1)
            .set_data(&[1, 2, 3, 4])
            .build();
        let mut io_buffer = [1, 0, 0, 1];
        let mut to_write = Some(&mut io_buffer[..]);
        {
            // Adds `BlockIoError::MediaBusy` error to prevent block device from accepting IO
            // requests.
            blk.io.io_errors = [BlockIoError::MediaBusy].into();
            let _timestamp_pauser = TimestampPauser::new();
            let mut blk_ex = blk.as_block_device_ex();
            blk_ex.write(1, &mut to_write, 1, 2).unwrap();
            assert!(!blk_ex.is_io_pending());
            blk_ex.abort().unwrap();
            assert_eq!(blk_ex.sync().unwrap(), Some(false));
            assert!(!blk_ex.take_io_buffer().unwrap().1)
        }
        assert_eq!(blk.io.storage, [1, 2, 3, 4]);

        let mut to_read = Some(&mut io_buffer[..]);
        {
            // Adds `BlockIoError::MediaBusy` error to prevent block device from accepting IO
            // requests.
            blk.io.io_errors = [BlockIoError::MediaBusy].into();
            let _timestamp_pauser = TimestampPauser::new();
            let mut blk_ex = blk.as_block_device_ex();
            blk_ex.read(1, &mut to_read, 1, 2).unwrap();
            assert!(!blk_ex.is_io_pending());
            blk_ex.abort().unwrap();
            assert_eq!(blk_ex.sync().unwrap(), Some(false));
            assert!(!blk_ex.take_io_buffer().unwrap().1)
        }
        assert_eq!(io_buffer, [1, 0, 0, 1]);
    }

    #[test]
    fn read_write_error_on_busy() {
        let mut blk = TestBlockDeviceBuilder::new()
            .set_alignment(1)
            .set_block_size(1)
            .set_data(&[1, 2, 3, 4])
            .build();
        let mut io_buffer = [1, 0, 0, 1];
        let mut to_write = Some(&mut io_buffer[..]);

        let mut io_buffer_other = [0u8; 4];
        let mut io_other_ref = Some(&mut io_buffer_other[..]);
        {
            let _timestamp_pauser = TimestampPauser::new();
            let mut blk_ex = blk.as_block_device_ex();
            blk_ex.write(1, &mut to_write, 1, 2).unwrap();
            assert!(blk_ex.write(1, &mut io_other_ref, 1, 2).is_err());
            assert!(io_other_ref.is_some());
            assert!(blk_ex.read(1, &mut io_other_ref, 1, 2).is_err());
            assert!(io_other_ref.is_some());
        }
    }

    #[test]
    fn read_write_retry_on_media_busy() {
        // Tests that `BlockIoError::MediaBusy` is only treated as a need to retry instead of
        // error by `BlockDeviceEx`.
        let mut blk = TestBlockDeviceBuilder::new()
            .set_alignment(1)
            .set_block_size(1)
            .set_data(&[1, 2, 3, 4])
            .build();

        let mut io_buffer = [1, 0, 0, 1];
        {
            blk.io.io_errors = [BlockIoError::MediaBusy].into();
            let mut to_read = Some(&mut io_buffer[..]);
            let mut blk_ex = blk.as_block_device_ex();
            blk_ex.read(1, &mut to_read, 1, 2).unwrap();
            assert_eq!(blk_ex.sync().unwrap(), Some(true));
        }
        assert_eq!(io_buffer, [1, 2, 3, 1]);

        {
            blk.io.io_errors = [BlockIoError::MediaBusy].into();
            let mut io_buffer = [1, 0, 0, 1];
            let mut to_write = Some(&mut io_buffer[..]);
            let mut blk_ex = blk.as_block_device_ex();
            blk_ex.write(1, &mut to_write, 1, 2).unwrap();
            assert_eq!(blk_ex.sync().unwrap(), Some(true));
        }
        assert_eq!(blk.io.storage, [1, 0, 0, 4]);
    }

    #[test]
    fn test_take_io_buffer_clear_status() {
        let mut blk = TestBlockDeviceBuilder::new()
            .set_alignment(1)
            .set_block_size(1)
            .set_data(&[1, 2, 3, 4])
            .build();

        let mut io_buffer_read = [1, 0, 0, 1];
        let mut io_buffer_write = [1, 0, 0, 1];
        {
            let mut blk_ex = blk.as_block_device_ex();
            {
                let timestamp_pauser = TimestampPauser::new();
                let mut to_read = Some(&mut io_buffer_read[..]);
                blk_ex.read(1, &mut to_read, 1, 2).unwrap();
                blk_ex.abort().unwrap();
                timestamp_pauser.resume();
                assert_eq!(blk_ex.sync().unwrap(), Some(false));
                assert!(!blk_ex.take_io_buffer().unwrap().1)
            }

            // Performs a write on the same `blk_ex`, verifies that the previous aborted status get
            // cleared when `take_io_buffer()` is called.
            {
                let mut to_write = Some(&mut io_buffer_write[..]);
                blk_ex.write(1, &mut to_write, 1, 2).unwrap();
                assert_eq!(blk_ex.sync().unwrap(), Some(true));
            }
        }
        assert_eq!(blk.io.storage, [1, 0, 0, 4]);
    }
}
