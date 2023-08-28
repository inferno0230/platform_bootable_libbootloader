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

#![cfg_attr(not(test), no_std)]

type Result = core::result::Result<(), &'static str>;

fn is_aligned(value: u64, alignment: u64) -> bool {
    value % alignment == 0
}

fn is_buffer_aligned(buffer: &[u8], alignment: u64) -> bool {
    is_aligned(buffer.as_ptr() as u64, alignment)
}

fn round_down(size: u64, alignment: u64) -> u64 {
    size - size % alignment
}

fn round_up(size: u64, alignment: u64) -> u64 {
    round_down(size + alignment - 1, alignment)
}

pub trait GblBlockDeviceInterface {
    /// Returns the block size of the underlying block device.
    fn block_size(&mut self) -> u64;

    /// Returns the total number of blocks of the underlying block device.
    fn num_blocks(&mut self) -> u64;

    /// Returns alignment requirement for buffers passed to `write_blocks()` and `read_blocks()`.
    fn buffer_alignment(&mut self) -> u64;

    /// Write blocks of data to the underlying block device
    ///
    /// * `blk_offset`: Offset in number of blocks to the block device.
    ///
    /// * `blk_count`:  Number of blocks to write to the block device. Implementation must
    ///   guarantees that exact number of blocks are written. Otherwise failure should be returned.
    ///
    /// * `data`: Buffer of data to write to the device. Callers of this method must ensure that
    ///   it is aligned according to buffer_alignment().
    fn write_blocks(&mut self, blk_offset: u64, blk_count: u64, data: &[u8]) -> Result;

    /// Read blocks of data from the underlying block device
    ///
    /// * `blk_offset`: Offset in number of blocks to the block device.
    ///
    /// * `blk_count`:  Number of blocks to read from the block device. Implementation must
    ///   guarantees that exact number of blocks are read. Otherwise failure should be returned.
    ///
    /// * `out`: Buffer to store the read data. Callers of this method ensure that it is aligned
    ///   according to buffer_alignment().
    fn read_blocks(&mut self, blk_offset: u64, blk_count: u64, out: &mut [u8]) -> Result;

    // Provided methods

    /// Read data from the underlying block device.
    ///
    /// * `offset`: Offset in number of bytes to the block device. Must be multiples of
    ///   block_size().
    ///
    /// * `out`: Buffer to store the read data. Callers of this method ensure that it is aligned
    ///   according to buffer_alignment() and the size is multiples of block_size().
    fn read(&mut self, offset: u64, out: &mut [u8]) -> Result {
        if !is_aligned(offset, self.block_size())
            || !is_aligned(out.len() as u64, self.block_size())
            || !is_buffer_aligned(out, self.buffer_alignment())
        {
            return Err("offset/buffer/size not aligned");
        }
        let blk_offset = round_down(offset, self.block_size());
        let blk_count = round_down(out.len() as u64, self.block_size());
        self.read_blocks(blk_offset, blk_count, out)
    }

    /// Write data to the underlying block device.
    ///
    /// * `offset`: Offset in number of bytes to the block device. Must be multiples of
    ///   block_size().
    ///
    /// * `out`: Buffer to store the read data. Callers of this method ensure that it is aligned
    ///   according to buffer_alignment() and the size is multiples of block_size().
    fn write(&mut self, offset: u64, data: &[u8]) -> Result {
        if !is_aligned(offset, self.block_size())
            || !is_aligned(data.len() as u64, self.block_size())
            || !is_buffer_aligned(data, self.buffer_alignment())
        {
            return Err("offset/size/buffer/ not aligned");
        }
        let blk_offset = round_down(offset, self.block_size());
        let blk_count = round_down(data.len() as u64, self.block_size());
        self.write_blocks(blk_offset, blk_count, data)
    }
}

fn read_aligned_offset_and_buffer<T: GblBlockDeviceInterface>(
    blk_dev: &mut T,
    offset: u64,
    out: &mut [u8],
    scratch: &mut [u8],
) -> Result {
    let aligned_read = round_down(out.len() as u64, blk_dev.block_size());
    let aligned = &mut out[..aligned_read as usize];
    blk_dev.read(offset, aligned)?;
    let unaligned = &mut out[aligned_read as usize..];
    if unaligned.len() == 0 {
        return Ok(());
    }
    // Read to block_alignment_scratch
    let block_scratch = &mut scratch[..blk_dev.block_size() as usize];
    blk_dev.read(offset + aligned_read, block_scratch)?;
    unaligned.clone_from_slice(block_scratch);
    Ok(())
}

fn read_aligned_buffer<T: GblBlockDeviceInterface>(
    blk_dev: &mut T,
    offset: u64,
    out: &mut [u8],
    scratch: &mut [u8],
) -> Result {
    if is_aligned(offset, blk_dev.block_size()) {
        return read_aligned_offset_and_buffer(blk_dev, offset, out, scratch);
    }

    let aligned_start =
        core::cmp::min(round_up(offset, blk_dev.block_size()), offset + out.len() as u64);
    let aligned_relative_offset = (aligned_start - offset) as usize;
    if aligned_relative_offset < out.len() {
        if is_buffer_aligned(&out[aligned_relative_offset..], blk_dev.buffer_alignment()) {
            // If new output address happens to be still buffered aligned, read directly.
            read_aligned_offset_and_buffer(
                blk_dev,
                aligned_start,
                &mut out[aligned_relative_offset..],
                scratch,
            )?;
        } else {
            // Otherwise read into `out` (assumed buffer aligned) and memmove to the correct
            // position
            let read_len = out.len() - aligned_relative_offset;
            read_aligned_offset_and_buffer(blk_dev, aligned_start, &mut out[..read_len], scratch)?;
            out.copy_within(..read_len, aligned_relative_offset);
        }
    }

    // Now read the unaligned part
    let block_scratch = &mut scratch[..blk_dev.block_size() as usize];
    let round_down_offset = round_down(offset, blk_dev.block_size());
    blk_dev.read(round_down_offset, block_scratch)?;
    let offset_relative = (offset - round_down_offset) as usize;
    let unaligned = &mut out[..(aligned_start - offset) as usize];
    unaligned.clone_from_slice(
        &block_scratch[offset_relative as usize..offset_relative + unaligned.len()],
    );
    Ok(())
}

fn read<T: GblBlockDeviceInterface>(
    blk_dev: &mut T,
    offset: u64,
    out: &mut [u8],
    buffer_alignment_scratch: &mut [u8],
    block_alignment_scratch: &mut [u8],
) -> Result {
    if is_buffer_aligned(out, blk_dev.buffer_alignment()) {
        return read_aligned_buffer(blk_dev, offset, out, block_alignment_scratch);
    }

    let out_addr_value = out.as_ptr() as u64;
    let unaligned_read = core::cmp::min(
        round_up(out_addr_value, blk_dev.buffer_alignment()) - out_addr_value,
        out.len() as u64,
    ) as usize;
    // Read unaligned part
    let scratch = &mut buffer_alignment_scratch[..unaligned_read];
    read_aligned_buffer(blk_dev, offset, scratch, block_alignment_scratch)?;
    out[..unaligned_read].clone_from_slice(scratch);

    if unaligned_read == out.len() {
        return Ok(());
    }
    // Read aligned part
    read_aligned_buffer(
        blk_dev,
        offset + unaligned_read as u64,
        &mut out[unaligned_read..],
        block_alignment_scratch,
    )
}

// Partition a given scratch into two suitable for use as `block_alignment_scratch` and
// `buffer_alignment_scratch` by read().
fn create_alignment_scratches<'a, T: GblBlockDeviceInterface>(
    blk_dev: &mut T,
    scratch: &'a mut [u8],
) -> core::result::Result<(&'a mut [u8], &'a mut [u8]), &'static str> {
    // Both scratches need to be buffered aligned.
    // Layout:
    // | unaglined | buffer_alignment_scratch | block_alignment_scratch |
    let addr_value = scratch.as_ptr() as u64;    
    let aligned_start = round_up(addr_value, blk_dev.buffer_alignment()) - addr_value;
    if aligned_start + blk_dev.buffer_alignment() + blk_dev.block_size() > scratch.len() as u64 {
        return Err("Given scratch is too small.");
    }
    Ok(scratch[aligned_start as usize..].split_at_mut(blk_dev.buffer_alignment() as usize))
}

pub struct GblBlockDevice<'a, T: GblBlockDeviceInterface> {
    scratch: &'a mut [u8],
    blk_dev: &'a mut T,
}

impl<T: GblBlockDeviceInterface> GblBlockDevice<'_, T> {
    pub fn read(&mut self, offset: u64, out: &mut [u8]) -> Result {
        let (buffer_alignment_scratch, block_alignment_scratch) =
            create_alignment_scratches(self.blk_dev, self.scratch)?;
        read(self.blk_dev, offset, out, buffer_alignment_scratch, block_alignment_scratch)
    }
}

#[cfg(test)]
mod test {
    use super::*;

    struct TestBlockDevice {
        block_size: u64,
        buffer_alignment: u64,
        storage: std::vec::Vec<u8>,
    }

    impl TestBlockDevice {
        pub fn new(buffer_alignment_in: u64, block_size_in: u64, num_blocks_in: u64) -> Self {
            Self {
                block_size: block_size_in,
                buffer_alignment: buffer_alignment_in,
                storage: vec![0; (block_size_in * num_blocks_in) as usize],
            }
        }
    }

    impl GblBlockDeviceInterface for TestBlockDevice {
        fn block_size(&mut self) -> u64 {
            self.block_size
        }

        fn num_blocks(&mut self) -> u64 {
            self.storage.len() as u64 / self.block_size()
        }

        fn buffer_alignment(&mut self) -> u64 {
            self.buffer_alignment
        }

        fn write_blocks(&mut self, blk_offset: u64, blk_count: u64, data: &[u8]) -> Result {
            assert!(is_buffer_aligned(data, self.buffer_alignment()));
            let start = (blk_offset * self.block_size()) as usize;
            let end = ((blk_offset + blk_count) * self.block_size()) as usize;
            self.storage[start..end].clone_from_slice(data);
            Ok(())
        }

        fn read_blocks(&mut self, blk_offset: u64, blk_count: u64, out: &mut [u8]) -> Result {
            assert!(is_buffer_aligned(out, self.buffer_alignment()));
            let start = (blk_offset * self.block_size()) as usize;
            let end = ((blk_offset + blk_count) * self.block_size()) as usize;
            out.clone_from_slice(&self.storage[start..end]);
            Ok(())
        }
    }

    #[test]
    fn test_test() {
        let mut block_alignment_scratch: [u8; 512] = [0; 512];
        let mut buffer_alignment_scratch: [u8; 512] = [0; 512];
        let mut blk_dev = TestBlockDevice::new(512, 512, 2);
        assert_eq!(0, 1);
    }
}
