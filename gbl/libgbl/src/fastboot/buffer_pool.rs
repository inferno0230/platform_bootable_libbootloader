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

use super::shared::Shared;
use core::{
    mem::{swap, take},
    ops::{Deref, DerefMut},
};
use gbl_async::yield_now;

/// Provides interfaces for allocating and deallocating buffers.
pub trait BufferPool {
    /// The type that can be dereferenced into a buffer.
    type Buffer: DerefMut<Target = [u8]>;

    /// Allocates a buffer.
    ///
    /// * Returns Some(_) on success.
    /// * Returns None if buffer is not available.
    fn allocate(&mut self) -> Option<Self::Buffer>;

    /// Deallocates a buffer.
    fn deallocate(&mut self, buf: Self::Buffer);
}

// Implements for all types of fixed size preallocated buffers, including `&mut [&mut [u8]]`,
// `Vec<Vec<u8>`, `&mut [Vec<u8>]` and `Vec<&mut [u8]>`.
impl<B, T> BufferPool for T
where
    B: DerefMut<Target = [u8]> + Default, // Can be `&mut [u8]`, `Vec<u8>`
    T: DerefMut<Target = [B]>,            // Can be `&mut [B]`, `Vec<B>`
{
    type Buffer = B;

    fn allocate(&mut self) -> Option<B> {
        self.iter_mut().find_map(|v| (v.len() > 0).then_some(take(v)))
    }

    fn deallocate(&mut self, mut buf: B) {
        swap(&mut buf, self.iter_mut().find(|v| v.len() == 0).unwrap());
    }
}

impl<T: BufferPool> Shared<T> {
    // Try allocate a [ScopedBuffer]
    pub(crate) fn allocate(&self) -> Option<ScopedBuffer<'_, T>> {
        self.borrow_mut().allocate().map(|v| ScopedBuffer::new(v, self))
    }

    // Allocates a [ScopedBuffer] and waits until succeed.
    pub(crate) async fn allocate_async(&self) -> ScopedBuffer<'_, T> {
        loop {
            match self.allocate() {
                Some(v) => return v,
                _ => yield_now().await,
            }
        }
    }
}

/// Represents a scoped buffer allocated by `BufferPool`.
pub(crate) struct ScopedBuffer<'a, T: BufferPool> {
    // Never None except during drop.
    buf: Option<T::Buffer>,
    pool: &'a Shared<T>,
    start: usize,
    // Not inclusive
    end: usize,
}

impl<'a, T: BufferPool> ScopedBuffer<'a, T> {
    fn new(buf: T::Buffer, pool: &'a Shared<T>) -> Self {
        let end = buf.as_ref().len();
        Self { buf: Some(buf), pool, start: 0, end }
    }

    /// Modify the bounds on the slice representation.
    ///
    /// # Args
    ///
    /// start: absolute start offset from the original start.
    /// end: absolute end, non-inclusive, from the original start.
    ///
    /// If `start` or `end` are out of bounds, `deref()` and `deref_mut()` will panic.
    ///
    /// Note: we can't modify or replace the buffer itself because deallocation
    ///       swaps the buffer into the backing store.
    ///       If setting the bounds replaced the buffer with a subslice, this could
    ///       gradually shrink the size of the download buffers.
    pub(crate) fn set_bounds(&mut self, start: usize, end: usize) {
        self.start = start;
        self.end = end;
    }
}

impl<T: BufferPool> Drop for ScopedBuffer<'_, T> {
    fn drop(&mut self) {
        self.pool.borrow_mut().deallocate(self.buf.take().unwrap())
    }
}

impl<T: BufferPool> Deref for ScopedBuffer<'_, T> {
    type Target = [u8];

    fn deref(&self) -> &Self::Target {
        &self.buf.as_ref().unwrap()[self.start..self.end]
    }
}

impl<T: BufferPool> DerefMut for ScopedBuffer<'_, T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.buf.as_mut().unwrap()[self.start..self.end]
    }
}
