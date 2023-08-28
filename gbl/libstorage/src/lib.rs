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

mod gpt;

type Result<T> = core::result::Result<T, &'static str>;

// Add two usize integers and check overflow
fn add(lhs: usize, rhs: usize) -> Result<usize> {
    match lhs.checked_add(rhs) {
        Some(res) => Ok(res),
        _ => Err("Add overflow"),
    }
}

// Substract two usize integers and check overflow
fn sub(lhs: usize, rhs: usize) -> Result<usize> {
    match lhs.checked_sub(rhs) {
        Some(res) => Ok(res),
        _ => Err("Minus overflow"),
    }
}

// Calculate remainders and check overflow
fn rem(lhs: usize, rhs: usize) -> Result<usize> {
    match lhs.checked_rem(rhs) {
        Some(res) => Ok(res),
        _ => Err("Remainder overflow"),
    }
}

fn mul(lhs: usize, rhs: usize) -> Result<usize> {
    match lhs.checked_mul(rhs) {
        Some(res) => Ok(res),
        _ => Err("Multiply overflow"),
    }
}

// Check if `value` is aligned to (multiples of) `alignment`
fn is_aligned(value: usize, alignment: usize) -> Result<bool> {
    Ok(rem(value, alignment)? == 0)
}

// Check if `buffer` address is aligned to `alignment`
fn is_buffer_aligned(buffer: &[u8], alignment: usize) -> Result<bool> {
    is_aligned(buffer.as_ptr() as usize, alignment)
}

fn round_down(size: usize, alignment: usize) -> Result<usize> {
    sub(size, rem(size, alignment)?)
}

fn round_up(size: usize, alignment: usize) -> Result<usize> {
    // equivalent to round_down(size + alignment - 1, alignment)
    round_down(add(size, sub(alignment, 1)?)?, alignment)
}

pub trait GblBlockDeviceInterface {
    /// Returns the block size of the underlying block device.
    fn block_size(&mut self) -> usize;

    /// Returns the total number of blocks of the underlying block device.
    fn num_blocks(&mut self) -> usize;

    /// Returns alignment requirement for buffers passed to `write_blocks()` and `read_blocks()`.
    fn alignment(&mut self) -> usize;

    /// Read blocks of data from the underlying block device
    ///
    /// * `blk_offset`: Offset in number of blocks to read the block device.
    ///
    /// * `blk_count`:  Number of blocks to read from the block device. Implementation must
    ///   guarantees that exact number of blocks are read. Otherwise failure should be returned.
    ///
    /// * `out`: Buffer to store the read data. Callers of this method ensure that it is aligned
    ///   according to alignment().
    fn read_blocks(&mut self, blk_offset: usize, blk_count: usize, out: &mut [u8]) -> Result<()>;

    // Provided method

    /// Read data from the underlying block device.
    ///
    /// * `offset`: Offset in number of bytes to the block device. Must be multiples of
    ///   block_size().
    ///
    /// * `out`: Buffer to store the read data. Callers of this method ensure that it is aligned
    ///   according to alignment() and the size is multiples of block_size().
    fn read(&mut self, offset: usize, out: &mut [u8]) -> Result<()> {
        if !is_aligned(offset, self.block_size())?
            || !is_aligned(out.len(), self.block_size())?
            || !is_buffer_aligned(out, self.alignment())?
        {
            return Err("offset/buffer/size not aligned");
        }
        let blk_offset = offset / self.block_size();
        let blk_count = out.len() / self.block_size();
        if add(blk_offset, blk_count)? > self.num_blocks() {
            return Err("Read overflow");
        }
        self.read_blocks(blk_offset, blk_count, out)
    }
}

// Read with block-aligned offset and aligned buffer. Size don't need to be block aligned.
fn read_aligned_offset_and_buffer<T: GblBlockDeviceInterface>(
    blk_dev: &mut T,
    offset: usize,
    out: &mut [u8],
    scratch: &mut [u8],
) -> Result<()> {
    let aligned_read = round_down(out.len(), blk_dev.block_size())?;
    let aligned = &mut out[..aligned_read];
    blk_dev.read(offset, aligned)?;
    let unaligned = &mut out[aligned_read..];
    if unaligned.len() == 0 {
        return Ok(());
    }
    // Read unalinged part.
    let block_scratch = &mut scratch[..blk_dev.block_size()];
    assert!(is_buffer_aligned(block_scratch, blk_dev.alignment())?);
    blk_dev.read(add(offset, aligned_read)?, block_scratch)?;
    unaligned.clone_from_slice(&block_scratch[..unaligned.len()]);
    Ok(())
}

// Read with aligned buffer. Offset and size don't need to be block unaligned.
fn read_aligned_buffer<T: GblBlockDeviceInterface>(
    blk_dev: &mut T,
    offset: usize,
    out: &mut [u8],
    scratch: &mut [u8],
) -> Result<()> {
    if is_aligned(offset, blk_dev.block_size())? {
        return read_aligned_offset_and_buffer(blk_dev, offset, out, scratch);
    }

    let aligned_start =
        core::cmp::min(round_up(offset, blk_dev.block_size())?, add(offset, out.len())?);
    let aligned_relative_offset = sub(aligned_start, offset)?;
    if aligned_relative_offset < out.len() {
        if is_buffer_aligned(&out[aligned_relative_offset..], blk_dev.alignment())? {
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
            let read_len = sub(out.len(), aligned_relative_offset)?;
            read_aligned_offset_and_buffer(blk_dev, aligned_start, &mut out[..read_len], scratch)?;
            out.copy_within(..read_len, aligned_relative_offset);
        }
    }

    // Now read the unaligned part
    let block_scratch = &mut scratch[..blk_dev.block_size()];
    let round_down_offset = round_down(offset, blk_dev.block_size())?;
    blk_dev.read(round_down_offset, block_scratch)?;
    let offset_relative = sub(offset, round_down_offset)?;
    let unaligned = &mut out[..aligned_relative_offset];
    unaligned
        .clone_from_slice(&block_scratch[offset_relative..add(offset_relative, unaligned.len())?]);
    Ok(())
}

// Partition a given scratch into two parts suitable for use as `buffer_alignment_scratch` and
// `block_alignment_scratch` in read().
fn split_scratch<'a, T: GblBlockDeviceInterface>(
    blk_dev: &mut T,
    scratch: &'a mut [u8],
) -> core::result::Result<(&'a mut [u8], &'a mut [u8]), &'static str> {
    // Layout: | unaglined | buffer_alignment_scratch | block_alignment_scratch |
    let addr_value = scratch.as_ptr() as usize;
    // Compute the position that is buffered-aligned.
    let aligned_start = sub(round_up(addr_value, blk_dev.alignment())?, addr_value)?;
    // From here we need (alignment + block_size) amount of buffer
    let total_size = add(add(aligned_start, blk_dev.alignment())?, blk_dev.block_size())?;
    if total_size > scratch.len() {
        return Err("Given scratch is too small. Suggested size: 2*alignment+block size");
    }
    Ok(scratch[aligned_start..].split_at_mut(blk_dev.alignment()))
}

fn read<T: GblBlockDeviceInterface>(
    blk_dev: &mut T,
    offset: usize,
    out: &mut [u8],
    scratch: &mut [u8],
) -> Result<()> {
    // Need two separate scratch buffers for handling buffer and block misalignment.
    let (buffer_alignment_scratch, block_alignment_scratch) = split_scratch(blk_dev, scratch)?;

    if is_buffer_aligned(out, blk_dev.alignment())? {
        return read_aligned_buffer(blk_dev, offset, out, block_alignment_scratch);
    }

    let out_addr_value = out.as_ptr() as usize;
    let unaligned_read = core::cmp::min(
        sub(round_up(out_addr_value, blk_dev.alignment())?, out_addr_value)?,
        out.len(),
    );
    // Read unaligned part
    let unaligned_out = &mut buffer_alignment_scratch[..unaligned_read];
    read_aligned_buffer(blk_dev, offset, unaligned_out, block_alignment_scratch)?;
    out[..unaligned_read].clone_from_slice(unaligned_out);

    if unaligned_read == out.len() {
        return Ok(());
    }
    // Read aligned part
    read_aligned_buffer(
        blk_dev,
        add(offset, unaligned_read)?,
        &mut out[unaligned_read..],
        block_alignment_scratch,
    )
}

/// An abstraction of a block device
///
/// * `blk_dev`: An implementation of `GblBlockDeviceInterface`.
///
/// * `scratch`: A scratch buffer to handle buffer misalignment and non block-aligned read range.
///   The size of the scratch needs to be at least (2*alignment+block_size).
///
/// See `TestBlockDevice` and test_read() for an example usage.
pub struct GblBlockDevice<'a, T: GblBlockDeviceInterface> {
    blk_dev: &'a mut T,
    scratch: &'a mut [u8],
}

impl<T: GblBlockDeviceInterface> GblBlockDevice<'_, T> {
    /// Read data from the block device
    ///
    /// * `offset`: Offset in number of bytes to read the block device.
    ///
    /// * `out`: Buffer to store the read data.
    ///
    /// * Returns success when exactly `out.len()` of bytes are read sucessfully.
    pub fn read(&mut self, offset: usize, out: &mut [u8]) -> Result<()> {
        read(self.blk_dev, offset, out, self.scratch)
    }

    pub fn blk_dev(&mut self) -> &mut T {
        self.blk_dev
    }
}

#[cfg(test)]
mod test {
    use super::*;

    struct TestBlockDevice {
        block_size: usize,
        alignment: usize,
        storage: std::vec::Vec<u8>,
    }

    impl TestBlockDevice {
        pub fn new(buffer_alignment_in: usize, block_size_in: usize, storage_size: usize) -> Self {
            let mut storage: std::vec::Vec<u8> = vec![0; storage_size];
            for i in 0..storage_size {
                storage[i] = i as u8;
            }

            Self { block_size: block_size_in, alignment: buffer_alignment_in, storage: storage }
        }

        pub fn storage(&mut self) -> &std::vec::Vec<u8> {
            &self.storage
        }
    }

    impl GblBlockDeviceInterface for TestBlockDevice {
        fn block_size(&mut self) -> usize {
            self.block_size
        }

        fn num_blocks(&mut self) -> usize {
            self.storage.len() / self.block_size()
        }

        fn alignment(&mut self) -> usize {
            self.alignment
        }

        fn read_blocks(
            &mut self,
            blk_offset: usize,
            blk_count: usize,
            out: &mut [u8],
        ) -> Result<()> {
            assert!(is_buffer_aligned(out, self.alignment())?);
            let start = blk_offset * self.block_size();
            let end = (blk_offset + blk_count) * self.block_size();
            out.clone_from_slice(&self.storage[start..end]);
            Ok(())
        }
    }

    #[derive(Debug)]
    struct TestCase {
        read_offset: usize,
        read_size: usize,
        misalignment: usize,
        alignment: usize,
        block_size: usize,
        storage_size: usize,
    }

    macro_rules! test_case {
        ($x0:expr, $x1:expr, $x2:expr, $x3:expr, $x4:expr, $x5:expr) => {
            TestCase {
                read_offset: $x0,
                read_size: $x1,
                misalignment: $x2,
                alignment: $x3,
                block_size: $x4,
                storage_size: $x5,
            }
        };
    }

    // Helper for generating test cases for a given buffer alignment value and block size.
    fn test_cases_base(alignment: usize, block_size: usize) -> Vec<TestCase> {
        let storage = 3 * block_size;
        vec![
            // offset
            //   |~~~~~~~~~~~~~size~~~~~~~~~~~~|
            //   |---------|---------|---------|
            test_case!(0, storage, 0, alignment, block_size, storage),
            // offset
            //   |~~~~~~~~~size~~~~~~~~~|
            //   |---------|---------|---------|
            test_case!(0, storage - 1, 0, alignment, block_size, storage),
            // offset
            //   |~~size~~|
            //   |---------|---------|---------|
            test_case!(0, block_size - 1, 0, alignment, block_size, storage),
            //     offset
            //       |~~~~~~~~~~~size~~~~~~~~~~|
            //   |---------|---------|---------|
            test_case!(1, storage - 1, 0, alignment, block_size, storage),
            //     offset
            //       |~~~~~~~~~size~~~~~~~~|
            //   |---------|---------|---------|
            test_case!(1, storage - 2, 0, alignment, block_size, storage),
            //     offset
            //       |~~~size~~~|
            //   |---------|---------|---------|
            test_case!(1, block_size, 0, alignment, block_size, storage),
            //   offset
            //     |~size~|
            //   |---------|---------|---------|
            test_case!(1, block_size - 2, 0, alignment, block_size, storage),
            // Same sets of test cases with an additional block added to `read_offset`
            test_case!(block_size, storage, 0, block_size, alignment, storage + block_size),
            test_case!(block_size, storage - 1, 0, block_size, alignment, storage + block_size),
            test_case!(block_size, block_size - 1, 0, block_size, alignment, storage + block_size),
            test_case!(block_size + 1, storage - 1, 0, block_size, alignment, storage + block_size),
            test_case!(block_size + 1, storage - 2, 0, block_size, alignment, storage + block_size),
            test_case!(block_size + 1, block_size, 0, block_size, alignment, storage + block_size),
            test_case!(
                block_size + 1,
                block_size - 2,
                0,
                block_size,
                alignment,
                storage + block_size
            ),
            // Same sets of test cases with unaligned output buffer ('misalignment` != 0)
            test_case!(0, storage, 1, alignment, block_size, storage),
            test_case!(0, storage - 1, 1, alignment, block_size, storage),
            test_case!(0, block_size - 1, 1, alignment, block_size, storage),
            test_case!(1, storage - 1, 1, alignment, block_size, storage),
            test_case!(1, storage - 2, 1, alignment, block_size, storage),
            test_case!(1, block_size, 1, alignment, block_size, storage),
            test_case!(1, block_size - 2, 1, alignment, block_size, storage),
            // Special cases where `read_offset` is not block aligned but buffer aligned. This can
            // trigger some internal optimization code path.
            test_case!(alignment, storage - alignment, 0, alignment, block_size, storage),
            test_case!(alignment, storage - alignment - 1, 0, alignment, block_size, storage),
        ]
    }

    fn test_cases() -> Vec<TestCase> {
        // Different alignment and block size
        let mut cases = test_cases_base(64, 512);
        cases.extend(test_cases_base(128, 1024));

        // Equal alignment and block size
        cases.extend(test_cases_base(512, 512));
        cases.extend(test_cases_base(1024, 1024));
        return cases;
    }

    struct AlignedBuffer {
        buffer: std::vec::Vec<u8>,
        alignment: usize,
    }

    impl AlignedBuffer {
        pub fn new(alignment: usize, size: usize) -> Self {
            let mut buffer = vec![0u8; size + alignment];
            Self { buffer, alignment }
        }

        pub fn get(&mut self) -> &mut [u8] {
            let addr = self.buffer.as_ptr() as usize;
            let mut aligned_start = round_up(addr, self.alignment).unwrap() - addr;
            let requested_size = self.buffer.len() - self.alignment;
            &mut self.buffer[aligned_start..aligned_start + requested_size]
        }
    }

    #[test]
    fn test_read() {
        for case in test_cases() {
            let mut blk_dev =
                TestBlockDevice::new(case.alignment, case.block_size, case.storage_size);

            let mut scratch: std::vec::Vec<u8> = vec![0; case.alignment * 2 + case.block_size];

            // Prepare read buffer
            let mut aligned_buf =
                AlignedBuffer::new(case.alignment, case.read_size + case.misalignment);
            let read =
                &mut aligned_buf.get()[case.misalignment..case.misalignment + case.read_size];
            let mut gbl_blk_dev = GblBlockDevice { blk_dev: &mut blk_dev, scratch: &mut scratch };
            gbl_blk_dev.read(case.read_offset, read).unwrap();
            assert_eq!(
                read.to_vec(),
                blk_dev.storage()[case.read_offset..case.read_offset + case.read_size].to_vec(),
                "Failed. Test case {:?}",
                case,
            );
        }
    }

    #[test]
    fn test_scratch_too_small() {
        let case = &test_cases()[0];

        // Worst case scenario: misalignment by just 1 bytes. Unaligned part is thus
        // (alignment - 1) bytes. Total scratch needs to be at least
        // (alignment - 1) + (alignment + block size)
        let mut scratch_buf =
            AlignedBuffer::new(case.alignment, case.block_size + 2 * case.alignment - 2);
        let mut scratch = &mut scratch_buf.get()[1..];

        let mut blk_dev = TestBlockDevice::new(case.alignment, case.block_size, case.storage_size);
        let mut aligned_buf =
            AlignedBuffer::new(case.alignment, case.read_size + case.misalignment);
        let read = &mut aligned_buf.get()[case.misalignment..case.misalignment + case.read_size];
        let mut gbl_blk_dev = GblBlockDevice { blk_dev: &mut blk_dev, scratch: &mut scratch };
        assert!(gbl_blk_dev.read(case.read_offset, read).is_err())
    }

    #[test]
    fn test_read_overflow() {
        let mut scratch = vec![0u8; 512]; // Don't care
        let mut blk_dev = TestBlockDevice::new(1, 1, 512);
        let mut gbl_blk_dev = GblBlockDevice { blk_dev: &mut blk_dev, scratch: &mut scratch };
        {
            let mut read = vec![0u8; 1];
            assert!(gbl_blk_dev.read(512, &mut read).is_err())
        }

        {
            let mut read = vec![0u8; 513];
            assert!(gbl_blk_dev.read(0, &mut read).is_err())
        }
    }

    #[test]
    fn test_read_arithmetic_overflow() {
        let mut scratch = vec![0u8; 512]; // Don't care
        let mut blk_dev = TestBlockDevice::new(1, 1, 512);
        let mut read = vec![0u8; 1];
        let mut gbl_blk_dev = GblBlockDevice { blk_dev: &mut blk_dev, scratch: &mut scratch };
        assert!(gbl_blk_dev.read(usize::MAX, &mut read).is_err())
    }
}
