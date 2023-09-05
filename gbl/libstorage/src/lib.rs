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

pub type Result<T> = core::result::Result<T, &'static str>;

/// A trait for reading/writing a block device
pub trait BlockDevice {
    /// Returns the block size of the block device.
    fn block_size(&mut self) -> usize;

    /// Returns the total number of blocks of the block device.
    fn num_blocks(&mut self) -> usize;

    /// Returns the alignment requirement for buffers passed to the `write_blocks()` and
    /// `read_blocks()` methods.
    fn alignment(&mut self) -> usize;

    /// Read blocks of data from the underlying block device
    ///
    /// * `blk_offset`: Offset in number of blocks to read the block device.
    ///
    /// * `blk_count`:  Number of blocks to read from the block device. Implementation must
    ///   guarantees that exact number of blocks are read. Otherwise failure should be returned.
    ///
    /// * `out`: Buffer to store the read data. Callers of this method ensures that it is
    ///   aligned according to alignment() and `out.len()` is multiples of `block_size()`.
    ///   Implementaion should guarantee that the number of bytes written equals `out.len()`.
    ///   Otherwise error should be returned.
    fn read_blocks(&mut self, blk_offset: usize, out: &mut [u8]) -> Result<()>;

    /// Write blocks of data from the underlying block device
    ///
    /// * `blk_offset`: Offset in number of blocks to read the block device.
    ///
    /// * `blk_count`:  Number of blocks to read from the block device. Implementation must
    ///   guarantees that exact number of blocks are read. Otherwise failure should be returned.
    ///
    /// * `data`: Buffer to store the read data. Callers of this method ensures that it is
    ///   aligned according to alignment() and `data.len()` is multiples of `block_size()`.
    ///   Implementaion should guarantee that the number of bytes written equals `data.len()`.
    ///   Otherwise error should be returned.
    fn write_blocks(&mut self, blk_offset: usize, data: &[u8]) -> Result<()>;
}

// Add two usize integers and check overflow
fn add(lhs: usize, rhs: usize) -> Result<usize> {
    lhs.checked_add(rhs).ok_or_else(|| "Add overflow")
}

// Substract two usize integers and check overflow
fn sub(lhs: usize, rhs: usize) -> Result<usize> {
    lhs.checked_sub(rhs).ok_or_else(|| "Minus overflow")
}

// Calculate remainders and check overflow
fn rem(lhs: usize, rhs: usize) -> Result<usize> {
    lhs.checked_rem(rhs).ok_or_else(|| "Remainder overflow")
}

fn mul(lhs: usize, rhs: usize) -> Result<usize> {
    lhs.checked_mul(rhs).ok_or_else(|| "Multiply overflow")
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

// Check read/write range and caculate offset in number of blocks.
fn check_range<T: BlockDevice>(blk_dev: &mut T, offset: usize, buffer: &[u8]) -> Result<usize> {
    // The following should be invariants if implementation is correct.
    assert!(is_aligned(offset, blk_dev.block_size())?);
    assert!(is_aligned(buffer.len(), blk_dev.block_size())?);
    assert!(is_buffer_aligned(buffer, blk_dev.alignment())?);
    let blk_offset = offset / blk_dev.block_size();
    let blk_count = buffer.len() / blk_dev.block_size();
    if add(blk_offset, blk_count)? > blk_dev.num_blocks() {
        return Err("Range overflow");
    }
    Ok(blk_offset)
}

// Read with block-aligned offset, length and aligned buffer
fn read_aligned_all<T: BlockDevice>(blk_dev: &mut T, offset: usize, out: &mut [u8]) -> Result<()> {
    let blk_offset = check_range(blk_dev, offset, out)?;
    blk_dev.read_blocks(blk_offset, out)
}

// Read with block-aligned offset and aligned buffer. Size don't need to be block aligned.
//   |~~~~~~~~~read~~~~~~~~~|
//   |---------|---------|---------|
fn read_aligned_offset_and_buffer<T: BlockDevice>(
    blk_dev: &mut T,
    offset: usize,
    out: &mut [u8],
    scratch: &mut [u8],
) -> Result<()> {
    assert!(is_aligned(offset, blk_dev.block_size())?);
    assert!(is_buffer_aligned(out, blk_dev.alignment())?);

    let aligned_read = round_down(out.len(), blk_dev.block_size())?;
    if aligned_read > 0 {
        read_aligned_all(blk_dev, offset, &mut out[..aligned_read])?;
    }
    let unaligned = &mut out[aligned_read..];
    if unaligned.len() == 0 {
        return Ok(());
    }
    // Read unalinged part.
    let block_scratch = &mut scratch[..blk_dev.block_size()];
    read_aligned_all(blk_dev, add(offset, aligned_read)?, block_scratch)?;
    unaligned.clone_from_slice(&block_scratch[..unaligned.len()]);
    Ok(())
}

// Read with aligned buffer. Offset and size don't need to be block unaligned.
// Case 1:
//            |~~~~~~read~~~~~~~|
//        |------------|------------|
// Case 2:
//          |~~~read~~~|
//        |---------------|--------------|
fn read_aligned_buffer<T: BlockDevice>(
    blk_dev: &mut T,
    offset: usize,
    out: &mut [u8],
    scratch: &mut [u8],
) -> Result<()> {
    assert!(is_buffer_aligned(out, blk_dev.alignment())?);

    if is_aligned(offset, blk_dev.block_size())? {
        return read_aligned_offset_and_buffer(blk_dev, offset, out, scratch);
    }

    let aligned_start =
        core::cmp::min(round_up(offset, blk_dev.block_size())?, add(offset, out.len())?);
    let aligned_relative_offset = sub(aligned_start, offset)?;
    if aligned_relative_offset < out.len() {
        if is_buffer_aligned(&out[aligned_relative_offset..], blk_dev.alignment())? {
            // If new output address is aligned, read directly.
            read_aligned_offset_and_buffer(
                blk_dev,
                aligned_start,
                &mut out[aligned_relative_offset..],
                scratch,
            )?;
        } else {
            // Otherwise read into `out` (assumed aligned) and memmove to the correct
            // position
            let read_len = sub(out.len(), aligned_relative_offset)?;
            read_aligned_offset_and_buffer(blk_dev, aligned_start, &mut out[..read_len], scratch)?;
            out.copy_within(..read_len, aligned_relative_offset);
        }
    }

    // Now read the unaligned part
    let block_scratch = &mut scratch[..blk_dev.block_size()];
    let round_down_offset = round_down(offset, blk_dev.block_size())?;
    read_aligned_all(blk_dev, round_down_offset, block_scratch)?;
    let offset_relative = sub(offset, round_down_offset)?;
    let unaligned = &mut out[..aligned_relative_offset];
    unaligned
        .clone_from_slice(&block_scratch[offset_relative..add(offset_relative, unaligned.len())?]);
    Ok(())
}

/// Returns the necessary size of `scratch` to pass to `read()` for the given
/// `blk_dev`
pub fn required_scratch_size<T: BlockDevice>(blk_dev: &mut T) -> Result<usize> {
    // block_size() + 2 * alignment()
    // This guarantees that we can craft out two aligned scratech buffers:
    // [u8; blk_dev.alignment()] and [u8; blk_dev.block_size())] respectively. They are
    // needed for handing buffer and range misalignment.
    add(mul(2, blk_dev.alignment())?, blk_dev.block_size())
}

// Partition scratch into two aligned slices: [u8; alignment()] and [u8; block_size())]
// for handling block and buffer misalingment respecitvely.
fn split_scratch<'a, T: BlockDevice>(
    blk_dev: &mut T,
    scratch: &'a mut [u8],
) -> Result<(&'a mut [u8], &'a mut [u8])> {
    if scratch.len() < required_scratch_size(blk_dev)? {
        return Err("Given scratch is too small");
    }
    let addr_value = scratch.as_ptr() as usize;
    let aligned_start = sub(round_up(addr_value, blk_dev.alignment())?, addr_value)?;
    Ok(scratch[aligned_start..].split_at_mut(blk_dev.alignment()))
}

/// Read data from the block device.
///
/// * `offset`: Offset in number of bytes.
///
/// * `out`: Buffer to store the read data.
///
/// * `scratch`: A buffer for the API to handle misalignment and non-block-aligned read range.
///   Its size must be at least `required_scratch_size(blk_dev)`.
///
/// * Returns success when exactly `out.len()` number of bytes are read.
///
/// # Examples
///
/// ```rust
/// pub struct RamBlockDevice {
///     storage: std::vec::Vec<u8>,
/// }
///
/// impl BlockDevice for RamBlockDevice {
///     fn block_size(&mut self) -> usize { 512 }
///     fn num_blocks(&mut self) -> usize { storage.len() / self.block_size() }
///     fn alignment(&mut self) -> usize { 64 }
///     fn read_blocks(
///         &mut self,
///         blk_offset: usize,
///         blk_count: usize,
///         out: &mut [u8],
///     ) -> Result<()> {
///         let start = blk_offset * self.block_size();
///         let end = (blk_offset + blk_count) * self.block_size();
///         out.clone_from_slice(&self.storage[start..end]);
///         Ok(())
///     }
/// }
///
/// let ram_block_dev = RamBlockDevice {storage: vec![0u8, 32 * 1024]};
///
/// // Preapre a scratch buffer, size calculated with `required_scratch_size()`.
/// let mut scratch = vec![0u8, required_scratch_size(&mut ram_block_dev)];
///
/// Read with arbitrary range and buffer without worrying about alignment.
/// let out = vec![0u8;1234]
/// read(ram_block_dev, 4321, out, &mut sratch).unwrap();
/// ```
pub fn read<T: BlockDevice>(
    blk_dev: &mut T,
    offset: usize,
    out: &mut [u8],
    scratch: &mut [u8],
) -> Result<()> {
    let (buffer_alignment_scratch, block_alignment_scratch) = split_scratch(blk_dev, scratch)?;

    if is_buffer_aligned(out, blk_dev.alignment())? {
        return read_aligned_buffer(blk_dev, offset, out, block_alignment_scratch);
    }

    // Buffer misalignment:
    // Case 1:
    //     |~~~~~~~~~~~~buffer~~~~~~~~~~~~|
    //   |----------------------|---------------------|
    //      blk_dev.alignment()
    //
    // Case 2:
    //    |~~~~~~buffer~~~~~|
    //  |----------------------|---------------------|
    //     blk_dev.alignment()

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

fn write_aligned_all<T: BlockDevice>(blk_dev: &mut T, offset: usize, data: &[u8]) -> Result<()> {
    let blk_offset = check_range(blk_dev, offset, data)?;
    blk_dev.write_blocks(blk_offset, data)
}

// Write with block-aligned offset and aligned buffer. `data.len()` can be unaligned.
//   |~~~~~~~~~size~~~~~~~~~|
//   |---------|---------|---------|
fn write_aligned_offset_and_buffer<T: BlockDevice>(
    blk_dev: &mut T,
    offset: usize,
    data: &[u8],
    scratch: &mut [u8],
) -> Result<()> {
    assert!(is_aligned(offset, blk_dev.block_size())?);
    assert!(is_buffer_aligned(data, blk_dev.alignment())?);

    let aligned_write = round_down(data.len(), blk_dev.block_size())?;
    if aligned_write > 0 {
        write_aligned_all(blk_dev, offset, &data[..aligned_write])?;
    }
    let unaligned = &data[aligned_write..];
    if unaligned.len() == 0 {
        return Ok(());
    }

    // Perform read-modify-write for the unaligned part
    let unaligned_start = add(offset, aligned_write)?;
    let block_scratch = &mut scratch[..blk_dev.block_size()];
    assert!(is_buffer_aligned(block_scratch, blk_dev.alignment())?);
    read_aligned_all(blk_dev, unaligned_start, block_scratch)?;
    block_scratch[..unaligned.len()].clone_from_slice(unaligned);
    write_aligned_all(blk_dev, unaligned_start, block_scratch)
}

// Write data to the device with immutable bytes slice as input. However, if `offset`/`data.len()`
// is not aligned to `blk_dev.block_size()` or data.as_ptr() is not aligned to
// `blk_dev.alignment()`, the API may reduce to a block by block read-modify-write in the worst
// case.
fn write_immut<T: BlockDevice>(
    blk_dev: &mut T,
    mut offset: usize,
    data: &[u8],
    scratch: &mut [u8],
) -> Result<()> {
    let (_, scratch) = split_scratch(blk_dev, scratch)?;
    let block_size = blk_dev.block_size();
    let block_scratch = &mut scratch[..block_size];
    let mut data_offset = 0;
    while data_offset < data.len() {
        if is_aligned(offset, blk_dev.block_size())?
            && is_buffer_aligned(&data[data_offset..], blk_dev.alignment())?
        {
            return write_aligned_offset_and_buffer(blk_dev, offset, &data[data_offset..], scratch);
        }

        let block_offset = round_down(offset, block_size)?;
        let copy_offset = offset - block_offset;
        let copy_size = core::cmp::min(data[data_offset..].len(), block_size - copy_offset);
        if copy_size < block_size {
            // Partial block copy. Perform read-modify-write
            read_aligned_all(blk_dev, block_offset, block_scratch)?;
        }
        block_scratch[copy_offset..copy_offset + copy_size]
            .clone_from_slice(&data[data_offset..data_offset + copy_size]);
        write_aligned_all(blk_dev, block_offset, block_scratch)?;
        data_offset += copy_size;
        offset += copy_size;
    }

    Ok(())
}

// Swap the position of sub segment [0..pos] and [pos..]
fn swap_slice(slice: &mut [u8], pos: usize) {
    let (left, right) = slice.split_at_mut(pos);
    left.reverse();
    right.reverse();
    slice.reverse();
}

// Write with aligned buffer. Offset and size don't need to be block aligned.
// Case 1:
//            |~~~~~~write~~~~~~~|
//        |------------|------------|
// Case 2:
//          |~~~write~~~|
//        |---------------|--------------|
fn write_aligned_buffer<T: BlockDevice>(
    blk_dev: &mut T,
    offset: usize,
    data: &mut [u8],
    scratch: &mut [u8],
) -> Result<()> {
    assert!(is_buffer_aligned(data, blk_dev.alignment())?);

    if is_aligned(offset, blk_dev.block_size())? {
        return write_aligned_offset_and_buffer(blk_dev, offset, data, scratch);
    }

    let aligned_start =
        core::cmp::min(round_up(offset, blk_dev.block_size())?, add(offset, data.len())?);
    let aligned_relative_offset = sub(aligned_start, offset)?;
    if aligned_relative_offset < data.len() {
        if is_buffer_aligned(&data[aligned_relative_offset..], blk_dev.alignment())? {
            // If new address is aligned, write directly.
            write_aligned_offset_and_buffer(
                blk_dev,
                aligned_start,
                &data[aligned_relative_offset..],
                scratch,
            )?;
        } else {
            let write_len = sub(data.len(), aligned_relative_offset)?;
            // Swap the offset-aligned part to the beginning of the buffer (assumed aligned)
            swap_slice(data, aligned_relative_offset);
            let res = write_aligned_offset_and_buffer(
                blk_dev,
                aligned_start,
                &data[..write_len],
                scratch,
            );
            // Swap the two parts back. Before checking the result.
            swap_slice(data, write_len);
            res?;
        }
    }

    // perform read-modify-write for the unaligned part.
    let block_scratch = &mut scratch[..blk_dev.block_size()];
    let round_down_offset = round_down(offset, blk_dev.block_size())?;
    read_aligned_all(blk_dev, round_down_offset, block_scratch)?;
    let offset_relative = sub(offset, round_down_offset)?;
    block_scratch[offset_relative..offset_relative + aligned_relative_offset]
        .clone_from_slice(&data[..aligned_relative_offset]);
    write_aligned_all(blk_dev, round_down_offset, block_scratch)
}

// Same as write_immut(). Expcet that the API takes a mutable reference of `data` instead.
// It does internal optimization that temporarily modifies `data` layout to minimize number of
// blk_dev.read_blocks()/blk_dev.write_blocks() calls (down to O(1)).
fn write_mut<T: BlockDevice>(
    blk_dev: &mut T,
    offset: usize,
    data: &mut [u8],
    scratch: &mut [u8],
) -> Result<()> {
    let (buffer_alignment_scratch, block_alignment_scratch) = split_scratch(blk_dev, scratch)?;
    if is_buffer_aligned(data, blk_dev.alignment())? {
        return write_aligned_buffer(blk_dev, offset, data, block_alignment_scratch);
    }

    // Buffer misalignment:
    // Case 1:
    //     |~~~~~~~~~~~~buffer~~~~~~~~~~~~|
    //   |----------------------|---------------------|
    //      blk_dev.alignment()
    //
    // Case 2:
    //    |~~~~~~buffer~~~~~|
    //  |----------------------|---------------------|
    //     blk_dev.alignment()

    // Write unaligned part
    let data_addr_value = data.as_ptr() as usize;
    let unaligned_write = core::cmp::min(
        sub(round_up(data_addr_value, blk_dev.alignment())?, data_addr_value)?,
        data.len(),
    );
    let mut unaligned_data = &mut buffer_alignment_scratch[..unaligned_write];
    unaligned_data.clone_from_slice(&data[..unaligned_write]);
    write_aligned_buffer(blk_dev, offset, &mut unaligned_data, block_alignment_scratch)?;
    if unaligned_write == data.len() {
        return Ok(());
    }

    // Write aligned part
    write_aligned_buffer(
        blk_dev,
        add(offset, unaligned_write)?,
        &mut data[unaligned_write..],
        block_alignment_scratch,
    )
}

/// Write data to the device.
///
/// * `offset`: Offset in number of bytes.
///
/// * `data`: Data to write. It needs to be either `&[u8]` or `&mut [u8]`.
///
/// * If `data` is a immutable reference `&[u8]`, when offset`/`data.len()` is not aligned to
///   `blk_dev.block_size()` or data.as_ptr() is not aligned to `blk_dev.alignment()`, the API may
///   reduce to a block by block read-modify-write in the worst case, which can be inefficient.
///
/// * If `data` is a mutable reference `&mut [u8]`. The API enables optimization which temporarily
///   changes `data` layout internally that reduces the number of calls to `blk_dev.write_blocks()`
///   to O(1) regardless of inputs alignment. This is the recommended usage.
///
/// * `scratch`: A buffer for the API to handle misalignment and non-block-aligned write range.
///   Its size must be at least `required_scratch_size(blk_dev)`.
///
/// * Returns success when exactly `data.len()` number of bytes are written.
pub fn write<T: BlockDevice, B>(
    blk_dev: &mut T,
    offset: usize,
    data: B,
    scratch: &mut [u8],
) -> Result<()>
where
    BlockWriter: BlockWrite<B>,
{
    BlockWriter::write(blk_dev, offset, data, scratch)
}

// A trait overload for `write()` to take a generic parameter `B`.
#[doc(hidden)]
pub trait BlockWrite<B> {
    fn write<T: BlockDevice>(
        blk_dev: &mut T,
        offset: usize,
        data: B,
        scratch: &mut [u8],
    ) -> Result<()>;

    fn len(data: &B) -> usize;
}

#[doc(hidden)]
pub struct BlockWriter;

impl BlockWrite<&[u8]> for BlockWriter {
    fn write<T: BlockDevice>(
        blk_dev: &mut T,
        offset: usize,
        data: &[u8],
        scratch: &mut [u8],
    ) -> Result<()> {
        write_immut(blk_dev, offset, data, scratch)
    }

    fn len(data: &&[u8]) -> usize {
        data.len()
    }
}

impl BlockWrite<&mut [u8]> for BlockWriter {
    fn write<T: BlockDevice>(
        blk_dev: &mut T,
        offset: usize,
        data: &mut [u8],
        scratch: &mut [u8],
    ) -> Result<()> {
        write_mut(blk_dev, offset, data, scratch)
    }

    fn len(data: &&mut [u8]) -> usize {
        data.len()
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use Vec;

    pub struct TestBlockDevice {
        pub block_size: usize,
        pub alignment: usize,
        pub storage: Vec<u8>,
    }

    impl TestBlockDevice {
        pub fn new(alignment: usize, block_size: usize, storage_size: usize) -> Self {
            // Initialize default storage content.
            let storage: Vec<u8> = (0..storage_size).map(|x| x as u8).collect();
            return Self::new_with_data(alignment, block_size, &storage);
        }

        pub fn new_with_data(alignment: usize, block_size: usize, data: &[u8]) -> Self {
            Self { block_size: block_size, alignment: alignment, storage: Vec::from(data) }
        }
    }

    impl BlockDevice for TestBlockDevice {
        fn block_size(&mut self) -> usize {
            self.block_size
        }

        fn num_blocks(&mut self) -> usize {
            self.storage.len() / self.block_size()
        }

        fn alignment(&mut self) -> usize {
            self.alignment
        }

        fn read_blocks(&mut self, blk_offset: usize, out: &mut [u8]) -> Result<()> {
            assert!(is_buffer_aligned(out, self.alignment())?);
            assert!(is_aligned(out.len(), self.block_size())?);
            let start = blk_offset * self.block_size();
            let end = start + out.len();
            out.clone_from_slice(&self.storage[start..end]);
            Ok(())
        }

        fn write_blocks(&mut self, blk_offset: usize, data: &[u8]) -> Result<()> {
            assert!(is_buffer_aligned(data, self.alignment())?);
            assert!(is_aligned(data.len(), self.block_size())?);
            let start = blk_offset * self.block_size();
            let end = start + data.len();
            self.storage[start..end].clone_from_slice(&data);
            Ok(())
        }
    }

    #[derive(Debug)]
    struct TestCase {
        rw_offset: usize,
        rw_size: usize,
        misalignment: usize,
        alignment: usize,
        block_size: usize,
        storage_size: usize,
    }

    macro_rules! test_case {
        ($x0:expr, $x1:expr, $x2:expr, $x3:expr, $x4:expr, $x5:expr) => {
            TestCase {
                rw_offset: $x0,
                rw_size: $x1,
                misalignment: $x2,
                alignment: $x3,
                block_size: $x4,
                storage_size: $x5,
            }
        };
    }

    // Helper for generating test cases for a given buffer alignment value and block size.
    // The cases contains different sceanrios of read/write windows w.r.t buffer/block alignmnet
    // boundary.
    fn test_cases_per_alignment_block_size(alignment: usize, block_size: usize) -> Vec<TestCase> {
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
            // Same sets of test cases but with an additional block added to `rw_offset`
            test_case!(block_size, storage, 0, alignment, block_size, storage + block_size),
            test_case!(block_size, storage - 1, 0, alignment, block_size, storage + block_size),
            test_case!(block_size, block_size - 1, 0, alignment, block_size, storage + block_size),
            test_case!(block_size + 1, storage - 1, 0, alignment, block_size, storage + block_size),
            test_case!(block_size + 1, storage - 2, 0, alignment, block_size, storage + block_size),
            test_case!(block_size + 1, block_size, 0, alignment, block_size, storage + block_size),
            test_case!(
                block_size + 1,
                block_size - 2,
                0,
                alignment,
                block_size,
                storage + block_size
            ),
            // Same sets of test cases but with unaligned output buffer ('misalignment` != 0)
            test_case!(0, storage, 1, alignment, block_size, storage),
            test_case!(0, storage - 1, 1, alignment, block_size, storage),
            test_case!(0, block_size - 1, 1, alignment, block_size, storage),
            test_case!(1, storage - 1, 1, alignment, block_size, storage),
            test_case!(1, storage - 2, 1, alignment, block_size, storage),
            test_case!(1, block_size, 1, alignment, block_size, storage),
            test_case!(1, block_size - 2, 1, alignment, block_size, storage),
            // Special cases where `rw_offset` is not block aligned but buffer aligned. This can
            // trigger some internal optimization code path.
            test_case!(alignment, storage - alignment, 0, alignment, block_size, storage),
            test_case!(alignment, storage - alignment - 1, 0, alignment, block_size, storage),
            test_case!(alignment, block_size, 0, alignment, block_size, storage),
            test_case!(alignment, block_size - alignment - 1, 0, alignment, block_size, storage),
        ]
    }

    fn test_cases() -> Vec<TestCase> {
        let mut cases = test_cases_per_alignment_block_size(64, 512);
        cases.extend(test_cases_per_alignment_block_size(512, 4096));
        return cases;
    }

    // Helper object for allocating aligned buffer.
    struct AlignedBuffer {
        buffer: Vec<u8>,
        alignment: usize,
        size: usize,
    }

    impl AlignedBuffer {
        pub fn new(alignment: usize, size: usize) -> Self {
            let buffer = vec![0u8; size + alignment];
            Self { buffer, alignment, size }
        }

        pub fn get(&mut self) -> &mut [u8] {
            let addr = self.buffer.as_ptr() as usize;
            let aligned_start = round_up(addr, self.alignment).unwrap() - addr;
            &mut self.buffer[aligned_start..aligned_start + self.size]
        }
    }

    #[test]
    fn test_read() {
        for case in test_cases() {
            let mut blk_dev =
                TestBlockDevice::new(case.alignment, case.block_size, case.storage_size);
            // Make an aligned buffer. A misaligned version is created by taking a sub slice that
            // starts at an unaligned offset. Becuase of this we need to allocate
            // `case.misalignment` more to accommodate it.
            let mut aligned_buf =
                AlignedBuffer::new(case.alignment, case.rw_size + case.misalignment);
            let out = &mut aligned_buf.get()[case.misalignment..case.misalignment + case.rw_size];
            let scratch = &mut vec![0u8; required_scratch_size(&mut blk_dev).unwrap()];
            read(&mut blk_dev, case.rw_offset, out, scratch).unwrap();
            assert_eq!(
                out.to_vec(),
                blk_dev.storage[case.rw_offset..case.rw_offset + case.rw_size].to_vec(),
                "Failed. Test case {:?}",
                case,
            );
        }
    }

    #[test]
    fn test_scratch_too_small() {
        let case = &test_cases()[0];
        let mut scratch = vec![0u8; case.block_size + 2 * case.alignment - 1];
        let mut blk_dev = TestBlockDevice::new(case.alignment, case.block_size, case.storage_size);
        assert!(read(&mut blk_dev, 0, &mut vec![0u8; case.block_size], &mut scratch).is_err());
    }

    #[test]
    fn test_read_overflow() {
        let mut blk_dev = TestBlockDevice::new(1, 1, 512);
        let scratch = &mut vec![0u8; required_scratch_size(&mut blk_dev).unwrap()];
        assert!(read(&mut blk_dev, 512, &mut vec![0u8; 1], scratch).is_err());
        assert!(read(&mut blk_dev, 0, &mut vec![0u8; 513], scratch).is_err());
    }

    #[test]
    fn test_read_arithmetic_overflow() {
        let mut blk_dev = TestBlockDevice::new(1, 1, 512);
        let scratch = &mut vec![0u8; required_scratch_size(&mut blk_dev).unwrap()];
        assert!(read(&mut blk_dev, usize::MAX, &mut vec![0u8; 1], scratch).is_err());
    }

    fn test_write_helper(write_func: fn(&mut TestBlockDevice, usize, &mut [u8]) -> Result<()>) {
        for case in test_cases() {
            let mut blk_dev =
                TestBlockDevice::new(case.alignment, case.block_size, case.storage_size);
            // Write a reverse version of the current data.
            let mut expected =
                blk_dev.storage[case.rw_offset..case.rw_offset + case.rw_size].to_vec();
            expected.reverse();
            // Make an aligned buffer. A misaligned version is created by taking a sub slice that
            // starts at an unaligned offset. Becuase of this we need to allocate
            // `case.misalignment` more to accommodate it.
            let mut aligned_buf =
                AlignedBuffer::new(case.alignment, case.rw_size + case.misalignment);
            let data = &mut aligned_buf.get()[case.misalignment..case.misalignment + case.rw_size];
            data.clone_from_slice(&expected);
            write_func(&mut blk_dev, case.rw_offset, data).unwrap();
            assert_eq!(
                expected,
                blk_dev.storage[case.rw_offset..case.rw_offset + case.rw_size].to_vec(),
                "Failed. Test case {:?}",
                case,
            );
            // Check that input is not modified.
            assert_eq!(expected, data, "Input is modified. Test case {:?}", case,);
        }
    }

    #[test]
    fn test_write() {
        test_write_helper(|blk_dev, offset, data: &mut [u8]| {
            let scratch = &mut vec![0u8; required_scratch_size(blk_dev).unwrap()];
            write(blk_dev, offset, data as &[u8], scratch)
        });
    }

    #[test]
    fn test_write_mut() {
        test_write_helper(|blk_dev, offset, data: &mut [u8]| {
            let scratch = &mut vec![0u8; required_scratch_size(blk_dev).unwrap()];
            write(blk_dev, offset, data, scratch)
        });
    }

    #[test]
    fn test_write_overflow() {
        let mut blk_dev = TestBlockDevice::new(1, 1, 512);
        let scratch = &mut vec![0u8; required_scratch_size(&mut blk_dev).unwrap()];
        assert!(write(&mut blk_dev, 512, vec![0u8; 1].as_mut_slice(), scratch).is_err());
        assert!(write(&mut blk_dev, 0, vec![0u8; 513].as_mut_slice(), scratch).is_err());

        assert!(write(&mut blk_dev, 512, vec![0u8; 1].as_slice(), scratch).is_err());
        assert!(write(&mut blk_dev, 0, vec![0u8; 513].as_slice(), scratch).is_err());
    }

    #[test]
    fn test_write_arithmetic_overflow() {
        let mut blk_dev = TestBlockDevice::new(1, 1, 512);
        let scratch = &mut vec![0u8; required_scratch_size(&mut blk_dev).unwrap()];
        assert!(write(&mut blk_dev, usize::MAX, vec![0u8; 1].as_mut_slice(), scratch).is_err());
        assert!(write(&mut blk_dev, usize::MAX, vec![0u8; 1].as_slice(), scratch).is_err());
    }
}
