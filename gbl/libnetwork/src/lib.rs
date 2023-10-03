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

//! The library implements a TCP/IP network stack for bare metal use.

#![cfg_attr(not(test), no_std)]

use core::cell::RefCell;
use core::mem::{align_of, size_of, ManuallyDrop, MaybeUninit};
use core::ops::{Deref, DerefMut};
use core::slice::{from_raw_parts, from_raw_parts_mut};

const FRAME_CACHE_SIZE: usize = 100;
const ETHERNET_FRAME_SIZE: usize = 1518;

fn aligned_sub_slice<'a, T>(buffer: &'a mut [u8]) -> Option<&'a mut [u8]> {
    let addr = buffer.as_ptr() as usize;
    let aligned = addr.checked_add(align_of::<T>() - 1)? & (!(align_of::<T>() - 1));
    match aligned - addr {
        off if off > buffer.len() => None,
        off => Some(&mut buffer[off..]),
    }
}

struct PoolInternal<'a, T> {
    objects: &'a mut [ManuallyDrop<T>],
    available_indices: &'a mut [usize],
    available: usize,
}

impl<'a, T: 'a> PoolInternal<'a, T> {
    const fn overhead() -> usize {
        align_of::<usize>() + align_of::<ManuallyDrop<T>>() - 2
    }

    const fn object_cost() -> usize {
        size_of::<usize>() + size_of::<ManuallyDrop<T>>()
    }

    const fn required_buffer_size(size: usize) -> usize {
        Self::overhead() + Self::object_cost() * size
    }
}

impl<'a, T> PoolInternal<'a, T> {
    fn new(buffer: &'a mut [u8]) -> Option<Self> {
        let pool_size = buffer.len().checked_sub(Self::overhead())? / Self::object_cost();
        if pool_size == 0 {
            return None;
        }

        let start = aligned_sub_slice::<usize>(buffer)?;
        let (indices_raw, mut objects) =
            start.split_at_mut(pool_size.checked_mul(size_of::<usize>()).unwrap());
        objects = aligned_sub_slice::<ManuallyDrop<T>>(objects)?;

        // Initialize `available_indices`
        // SAFETY: Buffer confirmed to have sufficient space.
        let available_indices: &mut [usize] =
            unsafe { from_raw_parts_mut(indices_raw.as_mut_ptr() as *mut _, pool_size) };
        for (i, val) in available_indices.iter_mut().enumerate() {
            *val = i;
        }

        Some(Self {
            // SAFETY: Buffer confirmed to have sufficient space.
            objects: unsafe { from_raw_parts_mut(objects.as_mut_ptr() as *mut _, pool_size) },
            available_indices: available_indices,
            available: pool_size,
        })
    }

    fn allocate(&mut self, init: T) -> Option<usize> {
        match self.available {
            0 => None,
            _ => {
                self.available -= 1;
                self.objects[self.available] = ManuallyDrop::new(init);
                Some(self.available)
            }
        }
    }

    fn deallocate(&mut self, idx: usize) {
        unsafe { ManuallyDrop::drop(&mut self.objects[idx]) };
        self.available_indices[self.available] = idx;
        self.available += 1;
    }

    fn get(&mut self, idx: usize) -> &'a mut T {
        let ptr = self.objects[idx].deref_mut() as *mut T;
        unsafe { ptr.as_mut().unwrap() }
    }
}

pub struct Pool<'a, T>(RefCell<PoolInternal<'a, T>>);

impl<'a, T> Pool<'a, T> {
    pub fn new(buffer: &'a mut [u8]) -> Option<Self> {
        Some(Pool(RefCell::new(PoolInternal::new(buffer)?)))
    }

    pub fn allocate(&'a self, init: T) -> Option<PoolObject<'a, T>> {
        self.0.borrow_mut().allocate(init).map(|idx| PoolObject { pool: self, idx: idx })
    }

    fn get(&self, idx: usize) -> &'a mut T {
        let mut pool = self.0.borrow_mut();
        pool.get(idx)
    }
}

pub struct PoolObject<'a, T> {
    pool: &'a Pool<'a, T>,
    idx: usize,
}

impl<'a, T> Deref for PoolObject<'a, T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        let mut pool = self.pool.0.borrow_mut();
        pool.get(self.idx)
    }
}

impl<'a, T> DerefMut for PoolObject<'a, T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        let mut pool = self.pool.0.borrow_mut();
        pool.get(self.idx)
    }
}

impl<'a, T> Drop for PoolObject<'a, T> {
    fn drop(&mut self) {
        let mut pool = self.pool.0.borrow_mut();
        pool.deallocate(self.idx);
    }
}

pub struct ListNode<T> {
    value: T,
    next: Option<usize>,
    prev: Option<usize>,
}

pub struct ListObject<'a, T>(PoolObject<'a, ListNode<'a, T>>);

impl<'a, T> Deref for ListObject<'a, T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        &self.0.deref().value
    }
}

impl<'a, T> DerefMut for ListObject<'a, T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0.deref_mut().value
    }
}

pub struct ListPool<'a, T>(Pool<'a, ListNode<'a, T>>);

impl<'a, T> ListPool<'a, T> {
    pub fn new(buffer: &'a mut [u8]) -> Option<Self> {
        Some(ListPool(Pool::<ListNode<'a, T>>::new(buffer)?))
    }

    pub fn allocate(&'a self, init: T) -> Option<ListObject<'a, T>> {
        Some(ListObject(self.0.allocate(ListNode { value: init, next: None })?))
    }
}

pub struct List<'a, T> {
    pool: &'a Pool<'a, ListNode<T>>,
    start: Option<usize>,
    last: Option<usize>,
    len: usize,
}

impl<'a, T> List<'a, T> {
    pub fn new(pool: &'a Pool<'a, ListNode<T>>) -> Self {
        Self { pool: pool, start: None, last: None, len: 0 }
    }

    pub fn push_back(&mut self, val: ListObject<'a, T>) -> Option<usize> {
        if val.0.pool as *const _ != self.pool as *const _ {
            return None;
        }
        // Take and own the allocated instance. Don't drop it.
        let mut taken = ManuallyDrop::<ListObject<'a, T>>::new(val);
        taken.0.prev = self.last;
        taken.0.next = None;
        match self.last {
            None => self.start = Some(taken.0.idx),
            Some(idx) => self.pool.get(idx).next = Some(taken.0.idx),
        };
        self.last = Some(taken.0.idx);
        self.len += 1;
        Some(self.len)
    }

    pub fn back(&self) -> Option<&mut T> {
        Some(&mut self.pool.get(self.last?).value)
    }

    pub fn pop_front(&mut self) -> Option<ListObject<'a, T>> {
        let idx = self.start?;
        self.start = self.pool.get(idx).next;
        self.pool.get(idx).next = None;
        self.pool.get(idx).prev = None;
        self.len -= 1;
        if self.len == 0 {
            self.last = None;
        }
        Some(ListObject(PoolObject { pool: self.pool, idx: idx }))
    }
}

impl<'a, T> Drop for List<'a, T> {
    fn drop(&mut self) {
        while self.pop_front().is_some() {}
    }
}

pub struct ListIter<'a, T> {
    pool: &'a Pool<'a, ListNode<T>>,
    idx: usize,
}

impl<'a, T> Iterator for ListIter<'a, T> {}

pub struct Frame {
    frame_buf: [u8; ETHERNET_FRAME_SIZE],
}

struct CircularBuffer<T, const N: usize> {
    array: [MaybeUninit<Option<T>>; N],
    start: usize,
    len: usize,
}

impl<T, const N: usize> Default for CircularBuffer<T, N> {
    fn default() -> Self {
        let mut ret =
            // Safety: Immediately initialized below.
            Self { array: unsafe { MaybeUninit::uninit().assume_init() }, start: 0, len: 0 };

        for value in &mut ret.array[..] {
            value.write(None);
        }

        ret
    }
}

impl<T, const N: usize> CircularBuffer<T, N> {
    fn offset(&self, off: usize) -> usize {
        self.start.checked_add(off).unwrap().checked_rem(N).unwrap()
    }

    pub fn push_back(&mut self, val: T) -> Option<()> {
        match self.len == 0 {
            true => None,
            false => {
                self.array[self.offset(self.len)].write(Some(val));
                self.len += 1;
                Some(())
            }
        }
    }

    pub fn pop_front(&mut self) -> Option<T> {
        match self.len == 0 {
            true => None,
            false => {
                let ret = self.start;
                self.start += 1;
                self.len -= 1;
                // Safety: `self.array` is initialized during construction and always get
                // initialized value in push_back()/pop_front().
                unsafe {
                    core::mem::replace(&mut self.array[ret], MaybeUninit::new(None)).assume_init()
                }
            }
        }
    }

    pub fn back(&mut self) -> Option<&T> {
        match self.len == 0 {
            true => None,
            false => {
                let ret = self.offset(self.len - 1);
                // Safety: `self.array` is initialized during construction and always get
                // initialized value in push_back()/pop_front().
                unsafe { self.array[ret].assume_init_ref().as_ref() }
            }
        }
    }

    pub fn insert<F: FnMut(&T) -> bool>(&mut self, mut val: T, mut pred: F) -> bool {
        if self.len == N {
            return false;
        }

        let num = self.len;
        let mut i: usize = 0;
        while i < num {
            let curr = self.pop_front().unwrap();
            if pred(&curr) {
                self.push_back(val).unwrap();
                break;
            }
            self.push_back(curr).unwrap();
            i += 1;
        }

        while i < num {
            let curr = self.pop_front().unwrap();
            self.push_back(curr).unwrap();
            i += 1;
        }

        self.len == num + 1
    }
}

struct Socket<'a, const N: usize> {
    data_frames: CircularBuffer<PoolObject<'a, Frame>, N>,
    pending_frames: CircularBuffer<PoolObject<'a, Frame>, N>,
}

struct Network<'a, const N: usize> {
    frame_pool: Pool<'a, Frame>,
    socket_pool: Pool<'a, Socket<'a, N>>,
    pending_frames: CircularBuffer<PoolObject<'a, Frame>, N>,
}

#[derive(Debug)]
struct NestedTestStruct {
    a0: usize,
}

impl Drop for NestedTestStruct {
    fn drop(&mut self) {
        println!("dropping NestedTestStruct: {:?}", self);
    }
}

#[derive(Debug)]
struct TestStruct {
    a0: usize,
    a1: NestedTestStruct,
}

impl Drop for TestStruct {
    fn drop(&mut self) {
        println!("dropping TestStruct: {:?}", self);
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use std::mem::ManuallyDrop;
    #[test]
    fn test_smoke() {
        {
            let mut a = TestStruct { a0: 123, a1: NestedTestStruct { a0: 456 } };
            let mut test_obj = ManuallyDrop::new(a);
            let mut b = TestStruct { a0: 123, a1: NestedTestStruct { a0: 123 } };
            test_obj = ManuallyDrop::new(b);
        }
        assert!(false);
    }

    #[test]
    fn test_socket() {
        let mut buffer = vec![0xa5u8; 1024 * 1024];
        let pool = Pool::<Socket<10>>::new(&mut buffer[..]).unwrap();
    }

    #[test]
    fn test_second_version() {
        {
            let mut buffer = vec![0xa5u8; 1024 * 1024];
            let pool = Pool::<TestStruct>::new(&mut buffer[..]).unwrap();
            {
                let mut a = pool
                    .allocate(TestStruct { a0: 123, a1: NestedTestStruct { a0: 456 } })
                    .unwrap();
                let mut b = pool
                    .allocate(TestStruct { a0: 321, a1: NestedTestStruct { a0: 654 } })
                    .unwrap();
                a.a0 = 1234;
                b.a0 = 4321;
            }
        }
        assert!(false);
    }

    #[test]
    fn test_linklist() {}
}
