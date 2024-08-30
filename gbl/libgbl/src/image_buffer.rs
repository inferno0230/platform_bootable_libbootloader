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

//! ImageBuffer is helper to store uninitialized memory buffer. And work with it allowing to read
//! into the buffer and retrieve initialized part.
//!
//! Similar to [ReadBuf] but works in no_std.

use core::mem::MaybeUninit;
use liberror::{Error, Result};

/// Wrapper class for buffer received with [get_buffer] function.
///
/// Helps to keep track of allocated/init memory and avoid getting same buffer more than once.
#[derive(Debug)]
pub struct ImageBuffer<'a> {
    buffer: Option<&'a mut [MaybeUninit<u8>]>,
    used_bytes: usize,
}

// TODO(sergiip) mark used bytes calls unsafe, since it relies on user initializing buffer.

// Unstable MaybeUninit API
// feature = "maybe_uninit_slice", issue = "63569"

// Assuming all the elements are initialized, get a mutable slice to them.
//
// # Safety
//
// It is up to the caller to guarantee that the `MaybeUninit<T>` elements
// really are in an initialized state.
// Calling this when the content is not yet fully initialized causes undefined behavior.
#[inline(always)]
unsafe fn slice_assume_init_mut<T>(slice: &mut [MaybeUninit<T>]) -> &mut [T] {
    // SAFETY: similar to safety notes for `slice_get_ref`, but we have a
    // mutable reference which is also guaranteed to be valid for writes.
    unsafe { &mut *(slice as *mut [MaybeUninit<T>] as *mut [T]) }
}

impl ImageBuffer<'_> {
    /// Create new ImageBuffer from buffer and used_bytes
    pub fn new(buffer: &'static mut [MaybeUninit<u8>]) -> ImageBuffer {
        ImageBuffer { buffer: Some(buffer), used_bytes: 0 }
    }

    /// Total buffer capacity.
    pub fn capacity(&self) -> usize {
        self.buffer.as_ref().unwrap().len()
    }

    /// Set length of the used part of the buffer.
    pub fn set_used(&mut self, len: usize) -> Result<()> {
        if len > self.capacity() {
            return Err(Error::BufferTooSmall(Some(len)));
        }
        self.used_bytes = len;
        Ok(())
    }

    /// Increase used part of the buffer by `len`
    pub fn add_used(&mut self, len: usize) -> Result<()> {
        let Some(new_len) = self.used_bytes.checked_add(len) else {
            return Err(Error::Other(Some("Used bytes overflow")));
        };
        if new_len > self.capacity() {
            return Err(Error::BufferTooSmall(Some(new_len)));
        }
        self.used_bytes = new_len;
        Ok(())
    }

    /// Return used and tail parts of the buffer
    pub fn get_split(&mut self) -> (&mut [u8], &mut [MaybeUninit<u8>]) {
        let (used, tail) = self.buffer.as_mut().unwrap().split_at_mut(self.used_bytes);
        // SAFETY
        //
        // ImageBuffer user guaranties that changing used elements means they were initialized.
        // And object assumes initialized only for slice [..used_bytes]
        let initialized = unsafe { slice_assume_init_mut(used) };
        (initialized, tail)
    }

    /// Slice of the buffer that is used
    pub fn used(&mut self) -> &mut [u8] {
        let (used, _) = self.get_split();
        used
    }

    /// Return part of the buffer that is not used
    pub fn tail(&mut self) -> &mut [MaybeUninit<u8>] {
        let (_, tail) = self.get_split();
        tail
    }
}

// TODO(sergiip)
/*
impl<'a> From<&'a mut [u8]> for ImageBuffer<'a> {
    fn from(buffer: &'a mut [u8]) -> ImageBuffer<'a> {
        ImageBuffer { buffer: Some(buffer), used_bytes: 0 }
    }
}
*/

impl AsRef<[MaybeUninit<u8>]> for ImageBuffer<'_> {
    fn as_ref(&self) -> &[MaybeUninit<u8>] {
        self.buffer.as_ref().unwrap()
    }
}

impl AsMut<[MaybeUninit<u8>]> for ImageBuffer<'_> {
    fn as_mut(&mut self) -> &mut [MaybeUninit<u8>] {
        self.buffer.as_mut().unwrap()
    }
}

// TODO(sergiip)
/*
impl From<Vec<u8>> for ImageBuffer {
    fn from(buf: Vec<u8>) -> ImageBuffer {
        ImageBuffer { buffer: Some(buf), used_bytes: 0 }
    }
}
*/

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_image_buffer_capacity() {
        assert_eq!(ImageBuffer::from(vec![0u8; 0].as_mut_slice()).capacity(), 0);
        assert_eq!(ImageBuffer::from(vec![0u8; 1].as_mut_slice()).capacity(), 1);
        assert_eq!(ImageBuffer::from(vec![0u8; 100].as_mut_slice()).capacity(), 100);
        assert_eq!(
            ImageBuffer::from(vec![0u8; 128 * 1024 * 1024].as_mut_slice()).capacity(),
            128 * 1024 * 1024
        );
    }

    #[test]
    fn test_image_buffer_used() {
        let mut buf = vec![0u8; 100];
        let mut img_buf = ImageBuffer::from(buf.as_mut_slice());
        assert_eq!(img_buf.used().len(), 0);
        img_buf.add_used(1).unwrap();
        assert_eq!(img_buf.used().len(), 1);
        img_buf.add_used(3).unwrap();
        assert_eq!(img_buf.used().len(), 4);
        assert_eq!(img_buf.add_used(1024), Err(Error::BufferTooSmall(Some(1028))));
        assert_eq!(img_buf.used().len(), 4);
    }

    #[test]
    fn test_image_buffer_set_used() {
        let mut buf = vec![0u8; 100];
        let mut img_buf = ImageBuffer::from(buf.as_mut_slice());
        img_buf.set_used(2).unwrap();
        assert_eq!(img_buf.used().len(), 2);
        img_buf.set_used(6).unwrap();
        assert_eq!(img_buf.used().len(), 6);
        assert_eq!(img_buf.set_used(101), Err(Error::BufferTooSmall(Some(101))));
        img_buf.set_used(100).unwrap();
        assert_eq!(img_buf.used().len(), 100);
    }

    #[test]
    fn test_image_buffer_get_split() {
        let mut buf = vec![0u8, 1, 2, 3];
        let mut img_buf = ImageBuffer::from(buf.as_mut_slice());
        assert_eq!(img_buf.used(), [].as_mut_slice());
        assert_eq!(img_buf.tail(), ([0, 1, 2, 3].as_mut_slice()));
        assert_eq!(img_buf.get_split(), ([].as_mut_slice(), [0, 1, 2, 3].as_mut_slice()));
        img_buf.set_used(2).unwrap();
        assert_eq!(img_buf.used(), [0, 1].as_mut_slice());
        assert_eq!(img_buf.tail(), [2, 3].as_mut_slice());
        assert_eq!(img_buf.get_split(), ([0, 1].as_mut_slice(), [2, 3].as_mut_slice()));
        img_buf.set_used(4).unwrap();
        assert_eq!(img_buf.used(), [0, 1, 2, 3].as_mut_slice());
        assert_eq!(img_buf.tail(), [].as_mut_slice());
        assert_eq!(img_buf.get_split(), ([0, 1, 2, 3].as_mut_slice(), [].as_mut_slice()));
    }
}
