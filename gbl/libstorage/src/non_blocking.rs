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

use crate::{BlockInfo, BlockIo, BlockIoError, Result, StorageError};
use core::marker::PhantomData;

/// `IoStatus` represents the status of a non-blocking IO.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum IoStatus {
    Aborted,
    Completed,
    Pending,
    NotFound,
}

/// `NonBlockingBlockIo` provides interfaces for performing non-blocking read/write.
///
/// # Safety
///
/// * Implementation must guarantee that `Self::check_status(<buffer>)` returns `IoStatus::Pending` if and only if it is retaining `<buffer>`. Once the IO is completed or aborted, implementation must stop returnning `IoStatus::Pending` and stop retaining the buffer until the it is passed to `read_blocks()`/`write_blocks()` again.
/// * If `Self::write_blocks()`/`Self::read_blocks()` returns error, the input buffer should not be retained.
/// * Implementation should stop retaining buffers of pending IOs after caller calls `abort()` successfully.
pub unsafe trait NonBlockingBlockIo {
    /// Returns a `BlockInfo` for the block device.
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
    /// * Returns Ok(()) if the IO request is accepted
    /// * Returns Err(BlockIoError::MediaBusy) if the device is busy and the caller should try again later.
    /// * Returns Err(BlockIoError::Others()) for other errors.
    ///
    /// # Safety
    ///
    /// * Caller must ensure that `buffer` points to a valid buffer.
    /// * If the method returns Ok(()), caller must ensure that `buffer` remains valid and has no other references until `Self::check_status(buffer)` no logner returns `IoStatus::Pending`.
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
    /// * Returns Ok(()) if the IO request is accepted
    /// * Returns Err(BlockIoError::MediaBusy) if the device is busy and the caller should try again later.
    /// * Returns Err(BlockIoError::Others()) for other errors.
    ///
    /// # Safety
    ///
    /// * Caller must ensure that `buffer` points to a valid buffer.
    /// * If the method returns Ok(()), caller must ensure that `buffer` remains valid and has no other references until `Self::check_status(buffer)` no logner returns `IoStatus::Pending`.
    unsafe fn read_blocks(
        &mut self,
        blk_offset: u64,
        buffer: *mut [u8],
    ) -> core::result::Result<(), BlockIoError>;

    /// Checks the status of the non-blocking request assoicated with a write buffer.
    ///
    /// # Args
    ///
    /// * `buf`: The buffer previously passed to `write_blocks()`
    ///
    /// # Returns
    ///
    /// Returns `IoStatus::NotFound` if the request is not found.
    /// Returns `IoStatus::Completed` if the request has been completed successfully. Implementation can stop tracking the request and should return `IoStatus::NotFound` on subsequent queries until the buffer is passed to `read_blocks()`/`write_blocks()` again.
    /// Returns `IoStatus::Pending` if the request is still pending.
    /// Returns `IoStatus::Aborted` if the request is aborted, i.e due to error or caller invoking `Self::abort()`. Implementation can stop trakcing the request and should return `IoStatus::NotFound` on subsequent queries until the buffer is passed to `read_blocks()`/`write_blocks()` again.
    fn check_status(&mut self, buf: *mut [u8]) -> IoStatus;

    /// Aborts pending non-blocking IO requests.
    fn abort(&mut self) -> core::result::Result<(), BlockIoError>;
}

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
                IoStatus::Aborted => return Err(BlockIoError::Others(Some("Read aborted"))),
                IoStatus::NotFound => panic!("Unexpected IoStatus::NotFound"),
            }
        }
    }
}

/// `BlockIoType` represents either a `BlockIo` or `NonBlockingBlockIo`.
pub enum BlockIoType<'a> {
    Blocking(&'a mut dyn BlockIo),
    NonBlocking(&'a mut dyn NonBlockingBlockIo),
}

impl<'a> From<&'a mut dyn BlockIo> for BlockIoType<'a> {
    fn from(val: &'a mut dyn BlockIo) -> Self {
        Self::Blocking(val)
    }
}

impl<'a> From<&'a mut dyn NonBlockingBlockIo> for BlockIoType<'a> {
    fn from(val: &'a mut dyn NonBlockingBlockIo) -> Self {
        Self::NonBlocking(val)
    }
}

impl<'a> BlockIoType<'a> {
    /// Casts to a `BlockIo` trait object.
    fn as_block_io(&mut self) -> &mut dyn BlockIo {
        match self {
            Self::Blocking(v) => *v,
            Self::NonBlocking(v) => v,
        }
    }

    /// Creates a sub-instance that borrows internal fields.
    fn sub_instance(&mut self) -> BlockIoType {
        match self {
            Self::Blocking(v) => BlockIoType::Blocking(*v),
            Self::NonBlocking(v) => BlockIoType::NonBlocking(*v),
        }
    }
}

/// `IoBuffer` wraps a raw buffer and keeps track of its use state in non-blocking IO.
enum IoBuffer<'a> {
    Ready(&'a mut [u8], IoStatus),
    // (Original buffer &mut [u8], subslice passed to non-blocking IO, phantom)
    Pending(*mut [u8], *mut [u8], PhantomData<&'a mut [u8]>),
}

impl Drop for IoBuffer<'_> {
    fn drop(&mut self) {
        // Panics if an `IoBuffer` goes out of scope in a pending state.
        assert!(matches!(self, Self::Ready(_, _)));
    }
}

impl<'a> IoBuffer<'a> {
    /// Creates a new instance
    fn new(buffer: &'a mut [u8]) -> Self {
        Self::Ready(buffer, IoStatus::Completed)
    }

    /// Gets the status.
    fn status(&self) -> IoStatus {
        match self {
            Self::Ready(_, status) => *status,
            _ => IoStatus::Pending,
        }
    }

    /// If the buffer is pending in a non-blocking IO
    fn is_pending(&self) -> bool {
        matches!(self.status(), IoStatus::Pending)
    }

    /// Returns if the corresponding IO is aborted.
    fn is_aborted(&self) -> bool {
        matches!(self.status(), IoStatus::Aborted)
    }

    /// Sets buffer to the pending state.
    ///
    /// Returns the pointer to the specified subrange for use by `NonBlockingBlockIo` interfaces
    fn set_pending(&mut self, io_offset: usize, io_size: usize) -> *mut [u8] {
        match self {
            Self::Ready(b, _) => {
                let ptr = &mut b[io_offset..][..io_size] as *mut [u8];
                *self = Self::Pending(*b as _, ptr, PhantomData);
                ptr
            }
            _ => unreachable!(),
        }
    }

    /// Gets the buffer if not pending
    fn get(&mut self) -> &mut [u8] {
        match self {
            Self::Ready(buffer, _) => buffer,
            _ => panic!("Usage error. Buffer not ready."),
        }
    }

    /// Updates the IO status
    fn update(&mut self, io: &mut dyn NonBlockingBlockIo) {
        match self {
            Self::Ready(_, _) => {}
            Self::Pending(buffer, ptr, _) => {
                match io.check_status(*ptr) {
                    IoStatus::NotFound => unreachable!(), // Usage error.
                    IoStatus::Pending => {}
                    v => {
                        // SAFETY:
                        // * `buffer` is a valid pointer
                        // * status is no longer pending, buffer is not retained any more.
                        *self = Self::Ready(unsafe { &mut **buffer }, v);
                    }
                }
            }
        }
    }

    /// Consumes and returns the raw buffer.
    fn take(mut self) -> &'a mut [u8] {
        match &mut self {
            Self::Ready(buffer, _) => {
                // IoBuffer has a drop implementation, thus we can't move buffer out directly.
                // The solution is to swap with an empty slice.
                let mut res = &mut [][..];
                core::mem::swap(&mut res, buffer);
                res
            }
            _ => unreachable!(), // Usage error.
        }
    }
}

/// `BlockDeviceEx` provides safe APIs for performing blocking/non-blocking read/write.
pub struct BlockDeviceEx<'a, 'b> {
    io: BlockIoType<'a>,
    current_io: Option<IoBuffer<'b>>,
}

impl<'a, 'b> BlockDeviceEx<'a, 'b> {
    /// Creates a new instance.
    pub fn new(io: BlockIoType<'a>) -> Self {
        Self { io, current_io: None }
    }

    /// Checks if any IO buffer is pending.
    pub fn is_pending(&self) -> bool {
        self.current_io.as_ref().map(|v| v.is_pending()).unwrap_or(false)
    }

    /// Updates the IO status for all IO buffers.
    pub fn update_status(&mut self) {
        let BlockIoType::NonBlocking(ref mut io) = self.io else {
            return;
        };

        match self.current_io.as_mut() {
            Some(buffer) => buffer.update(*io),
            _ => {}
        }
    }

    /// Polls and updates IO status
    ///
    /// Returns Ok(true) if the IO is no longer pending or there is no in-progress IO.
    /// Returns Ok(false) if IO is still pending.
    fn poll(&mut self) -> Result<bool> {
        if self.current_io.is_none() {
            return Ok(true);
        }
        self.update_status();
        Ok(!self.is_pending())
    }

    /// Abort the current IO.
    pub fn abort(&mut self) -> Result<()> {
        match &mut self.io {
            BlockIoType::NonBlocking(io) => Ok(io.abort()?),
            _ => Ok(()),
        }
    }

    /// Checks if any IO is aborted.
    pub fn is_aborted(&self) -> bool {
        match self.current_io.as_ref() {
            Some(buffer) => buffer.is_aborted(),
            _ => false,
        }
    }

    /// Waits until the IO is completed or aborted
    pub fn sync(&mut self) -> Result<()> {
        while !self.poll()? && !self.is_aborted() {}
        Ok(())
    }

    /// Checks whether an IO is currently in progress.
    fn check_busy(&self) -> Result<()> {
        // No IO implies not pending.
        match self.current_io.is_some() {
            true => Err(StorageError::NotReady),
            _ => Ok(()),
        }
    }

    // Writes data to the block device.
    pub fn write(
        &mut self,
        dst_offset: u64,
        buffer: &'b mut [u8],
        buffer_offset: usize,
        size: usize,
    ) -> Result<()> {
        self.check_busy()?;
        let blk_size = self.block_size();
        assert_eq!(dst_offset % blk_size, 0);
        let mut buffer = IoBuffer::new(buffer);
        write_io_buffer(&mut self.io, dst_offset / blk_size, &mut buffer, buffer_offset, size)?;
        self.current_io = Some(buffer);
        Ok(())
    }

    // Reads data from the block device
    pub fn read(
        &mut self,
        dst_offset: u64,
        buffer: &'b mut [u8],
        buffer_offset: usize,
        size: usize,
    ) -> Result<()> {
        self.check_busy()?;
        let blk_size = self.block_size();
        assert_eq!(dst_offset % blk_size, 0);
        let mut buffer = IoBuffer::new(buffer);
        read_io_buffer(&mut self.io, dst_offset / blk_size, &mut buffer, buffer_offset, size)?;
        self.current_io = Some(buffer);
        Ok(())
    }

    /// Returns an instance that borrow the internal field.
    fn sub_instance(&mut self) -> Result<BlockDeviceEx> {
        self.check_busy()?;
        Ok(BlockDeviceEx { io: self.io.sub_instance(), current_io: None })
    }

    /// Performs blocking write.
    pub fn write_blocking(&mut self, offset: u64, data: &mut [u8]) -> Result<()> {
        // Creates a local sub instance to make all its lifetime parameters local so that `data` meets the lifetime requirement of `Self::write()`
        let mut sub = self.sub_instance()?;
        sub.write(offset, data, 0, data.len())?;
        sub.sync().unwrap();
        match sub.is_aborted() {
            true => Err(StorageError::IoAborted),
            _ => Ok(()),
        }
    }

    /// Performs blocking read.
    pub fn read_blocking(&mut self, offset: u64, out: &mut [u8]) -> Result<()> {
        let mut sub = self.sub_instance()?;
        sub.read(offset, out, 0, out.len())?;
        sub.sync().unwrap();
        match sub.is_aborted() {
            true => Err(StorageError::IoAborted),
            _ => Ok(()),
        }
    }

    /// Retrieves the IO buffer if it is completed/aborted.
    pub fn take_io_buffer(&mut self) -> Result<&'b mut [u8]> {
        match self.current_io {
            None => Err(StorageError::NotExist),
            Some(_) => match self.poll()? || self.is_aborted() {
                true => Ok(self.current_io.take().unwrap().take()),
                _ => Err(StorageError::NotReady),
            },
        }
    }
}

impl Drop for BlockDeviceEx<'_, '_> {
    fn drop(&mut self) {
        self.sync().unwrap();
    }
}

/// A helper to write an IO buffer to the block device.
fn write_io_buffer(
    io: &mut BlockIoType,
    blk_offset: u64,
    buffer: &mut IoBuffer,
    buffer_offset: usize,
    size: usize,
) -> Result<()> {
    let data = &mut buffer.get()[buffer_offset..][..size];
    assert_eq!(data.as_ptr() as usize % usize::try_from(io.as_block_io().alignment()).unwrap(), 0);
    assert_eq!(size % usize::try_from(io.as_block_io().block_size()).unwrap(), 0);
    Ok(match io {
        BlockIoType::Blocking(io) => io.write_blocks(blk_offset, data),
        BlockIoType::NonBlocking(io) => {
            let ptr = buffer.set_pending(buffer_offset, size);
            // SAFETY:
            // `buffer.set_pending()` makes sure that no safe code can use the buffer until it is set ready by `IoBuffer::update_status()` when status is not `IoStatus::Pending`.
            // On drop, `IoBuffer` checks whether the buffer is still pending and will panic if it is.
            unsafe { (*io).write_blocks(blk_offset, ptr) }
        }
    }?)
}

/// A helper to read data from a block device to an IO buffer.
fn read_io_buffer(
    io: &mut BlockIoType,
    blk_offset: u64,
    buffer: &mut IoBuffer,
    buffer_offset: usize,
    size: usize,
) -> Result<()> {
    let out = &mut buffer.get()[buffer_offset..][..size];
    assert_eq!(out.as_ptr() as usize % usize::try_from(io.as_block_io().alignment()).unwrap(), 0);
    assert_eq!(size % usize::try_from(io.as_block_io().block_size()).unwrap(), 0);
    Ok(match io {
        BlockIoType::Blocking(io) => io.read_blocks(blk_offset, out),
        BlockIoType::NonBlocking(io) => {
            let ptr = buffer.set_pending(buffer_offset, size);
            // SAFETY:
            // `buffer.set_pending()` makes sure that no safe code can use the buffer until it is set ready by `IoBuffer::update_status()` when status is not `IoStatus::Pending`.
            // On drop, `IoBuffer` checks whether the buffer is still pending and will panic if it is.
            unsafe { (*io).read_blocks(blk_offset, ptr) }
        }
    }?)
}

#[cfg(test)]
mod test {}
