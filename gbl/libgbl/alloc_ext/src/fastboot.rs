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

//! This module provides extended GBL Fastboot APIs when alloc is available.

use core::pin::Pin;
use libgbl::{
    fastboot::{
        run_gbl_fastboot_custom_container, BufferPool, FixedSizePinItemContainer, GblTcpStream,
        GblUsbTransport, PinItemContainer, PinItemContainerCreator,
    },
    GblOps,
};

/// Wrapper of `Vec<Pin<Box<T>>>`
struct VecPin<T>(Vec<Pin<Box<T>>>);

// An implementation of `PinItemContainer` backed by `Vec<Pin<Box<T>>>`.
impl<T> PinItemContainer for VecPin<T> {
    type Item = T;

    fn add(&mut self, val: Self::Item) -> Result<(), Self::Item> {
        Ok(self.0.push(Box::pin(val)))
    }

    fn for_each(&mut self, mut cb: impl FnMut(Pin<&mut Self::Item>) -> bool) {
        // Iterates from the end because we swap_remove with the last element.
        for i in (0..self.0.len()).rev() {
            cb(self.0[i].as_mut()).then(|| self.0.swap_remove(i));
        }
    }
}

// Creates `Vec<Pin<Box<T>>>`
struct PinItemContainerHeap {}

impl PinItemContainerCreator for PinItemContainerHeap {
    fn create<T>(&mut self, _init: impl Fn() -> T) -> impl PinItemContainer<Item = T> {
        VecPin(vec![])
    }
}

// Creates a `FixedSizePinItemContainer` backed by preallocated `Vec<Pin<Box<T>>>`.
struct PinItemContainerPreallocated(usize);

impl PinItemContainerCreator for PinItemContainerPreallocated {
    fn create<T>(&mut self, init: impl Fn() -> T) -> impl PinItemContainer<Item = T> {
        let mut preallocated = vec![];
        preallocated.resize_with(self.0, || Box::pin(init()));
        FixedSizePinItemContainer::from(preallocated)
    }
}

/// A BufferPool implementation using heap allocation.
struct HeapBufferPool(usize);

impl BufferPool for HeapBufferPool {
    type Buffer = Vec<u8>;

    fn allocate(&mut self) -> Option<Self::Buffer> {
        Some(vec![0u8; self.0])
    }

    fn deallocate(&mut self, _: Self::Buffer) {}
}

/// Runs GBL fastboot with dynamically allocated async worker tasks and buffers.
///
/// # Args:
///
/// * `gbl_ops`: An instance of [GblOps].
/// * `download_buffers`: An list of shared download buffers guarded by Mutex.
/// * `buffer_size`: Size of the download buffer per allocation.
/// * `usb`: An optional implementation of [GblUsbTransport].
/// * `tcp`: An optional implementation of [GblTcpStream].
pub async fn run_gbl_fastboot_alloc<'a>(
    gbl_ops: &mut impl GblOps<'a>,
    buffer_size: usize,
    usb: Option<impl GblUsbTransport>,
    tcp: Option<impl GblTcpStream>,
) {
    run_gbl_fastboot_custom_container(
        gbl_ops,
        PinItemContainerHeap {},
        HeapBufferPool(buffer_size),
        usb,
        tcp,
    )
    .await;
}

/// Runs GBL fastboot with preallocated number of async worker tasks and buffers.
///
/// # Args:
///
/// * `gbl_ops`: An instance of [GblOps].
/// * `buffer_size`: Size of the download buffer per pre-allocation.
/// * `num_buffers`: Numer of preallocated buffers.
/// * `num_tasks`: Numer of preallocated async worker tasks.
/// * `usb`: An optional implementation of [GblUsbTransport].
/// * `tcp`: An optional implementation of [GblTcpStream].
pub async fn run_gbl_fastboot_prealloc<'a>(
    gbl_ops: &mut impl GblOps<'a>,
    buffer_size: usize,
    num_buffers: usize,
    num_tasks: usize,
    usb: Option<impl GblUsbTransport>,
    tcp: Option<impl GblTcpStream>,
) {
    run_gbl_fastboot_custom_container(
        gbl_ops,
        PinItemContainerPreallocated(num_tasks),
        vec![vec![0u8; buffer_size]; num_buffers],
        usb,
        tcp,
    )
    .await;
}

#[cfg(test)]
mod test {}
