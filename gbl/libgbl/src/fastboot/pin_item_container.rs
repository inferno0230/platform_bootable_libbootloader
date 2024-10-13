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
use core::{future::Future, ops::DerefMut, pin::Pin};
use gbl_async::{poll, yield_now};

/// Container abstraction that stores item of type `Self::Item` at pinned memory location.
pub trait PinItemContainer {
    /// The type of Item.
    type Item: Sized;

    /// Adds a new item to the container and pins it in memory.
    ///
    /// * Returns Ok(()) on success.
    /// * Returns Err(val) if the container runs out of capacity.
    fn add(&mut self, val: Self::Item) -> Result<(), Self::Item>;

    /// Calls the provided closure on each item. Removes the item if the closure returns true.
    fn for_each(&mut self, cb: impl FnMut(Pin<&mut Self::Item>) -> bool);

    /// Returns the number of items.
    fn size(&mut self) -> usize {
        let mut res = 0;
        self.for_each(|_| {
            res += 1;
            false
        });
        res
    }
}

/// Defines an interface for creating a [PinItemContainer] for arbitrary item type.
///
/// This should typically be implemented using alloc such as `Vec<Pin<Box<T>>>`
///
/// This is typically for users that can create collection type such as `Vec<Pin<Box<T>>>`. In most cases, implementation should falls in one of the two cases;
pub trait PinItemContainerCreator {
    /// Creates an instance of [PinItemContainer] for any given type.
    ///
    /// * `init`: A closure that returns a default value for the Item type.
    fn create<T>(&mut self, init: impl Fn() -> T) -> impl PinItemContainer<Item = T>;
}

/// A [PinItemContainer] backed by a fixed size array/slice.
pub struct FixedSizePinItemContainer<A> {
    arr: A,
    size: usize,
}

impl<A> From<A> for FixedSizePinItemContainer<A> {
    fn from(arr: A) -> Self {
        Self { arr, size: 0 }
    }
}

impl<I, T, A> PinItemContainer for FixedSizePinItemContainer<A>
where
    I: Sized,
    T: DerefMut<Target = I>,        // i.e. `&mut I`, or `I` or `Box<I>`
    A: DerefMut<Target = [Pin<T>]>, // i.e. `Vec<Pin<T>>` or `&mut [Pin<T>]` or `Box<..>`
{
    type Item = I;

    fn add(&mut self, val: Self::Item) -> Result<(), Self::Item> {
        match self.size < self.arr.len() {
            true => {
                self.arr[self.size].as_mut().set(val);
                self.size += 1;
                Ok(())
            }
            _ => Err(val),
        }
    }

    fn for_each(&mut self, mut cb: impl FnMut(Pin<&mut Self::Item>) -> bool) {
        for i in (0..self.size).rev() {
            if cb(self.arr[i].as_mut()) {
                // Swap removes with the last element.
                self.size -= 1;
                self.arr.swap(i, self.size);
            }
        }
    }
}

impl<T: PinItemContainer> Shared<T> {
    /// Wrapper of `PinItemContainer::add`.
    pub(crate) fn add(&self, val: T::Item) -> Result<(), T::Item> {
        self.borrow_mut().add(val)
    }

    /// Adds a new item, keep retrying until the operation is successful.
    pub(crate) async fn add_async(&self, val: T::Item) {
        let mut val = self.add(val);
        while let Err(v) = val {
            yield_now().await;
            val = self.add(v);
        }
    }
}

impl<T: PinItemContainer> Shared<T>
where
    T::Item: Future,
{
    /// Polls each [Future] once. Returns the reminiang
    pub(crate) fn poll_all(&self) -> usize {
        let mut res = 0;
        self.borrow_mut().for_each(|mut v| {
            let completed = poll(&mut v).is_some();
            res += completed.then_some(0).unwrap_or(1);
            completed
        });
        res
    }

    /// Runs until all [Future] are completed.
    pub(crate) fn run(&self) {
        while self.poll_all() > 0 {
            self.poll_all();
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use core::pin::pin;
    use std::collections::BTreeSet;

    #[test]
    fn test_fixed_size_pin_container_add() {
        let mut container: FixedSizePinItemContainer<_> =
            (0..2).map(|v| Box::pin(v)).collect::<Vec<_>>().into();
        container.add(1).unwrap();
        container.add(2).unwrap();
        assert_eq!(container.add(3), Err(3));
    }

    /// Helper to collect items form a [PinItemContainer] into a set.
    fn collect<I: Copy + Ord, T: PinItemContainer<Item = I>>(val: &mut T) -> BTreeSet<I> {
        let mut out = BTreeSet::new();
        val.for_each(|v| {
            out.insert(*v);
            false
        });
        out
    }

    #[test]
    fn test_fixed_size_pin_container_for_each() {
        let mut container: FixedSizePinItemContainer<_> =
            (0..3).map(|v| Box::pin(v)).collect::<Vec<_>>().into();
        container.add(5).unwrap();
        container.add(6).unwrap();
        container.add(7).unwrap();
        assert_eq!(collect(&mut container), [5, 6, 7].into());

        // Test remove behavior
        container.for_each(|v| *v == 6);
        assert_eq!(collect(&mut container), [5, 7].into());
    }

    #[test]
    fn test_fixed_size_pin_container_add_async() {
        let container: FixedSizePinItemContainer<_> =
            (0..2).map(|v| Box::pin(v)).collect::<Vec<_>>().into();
        let shared: Shared<_> = container.into();
        poll(&mut pin!(shared.add_async(1))).unwrap();
        poll(&mut pin!(shared.add_async(2))).unwrap();
        let mut fut = pin!(shared.add_async(3));
        assert!(poll(&mut fut).is_none());
        // Removes an element.
        shared.borrow_mut().for_each(|v| *v == 2);
        assert!(poll(&mut fut).is_some());
    }

    #[test]
    fn test_fixed_size_pin_container_poll_all() {
        let mut container: FixedSizePinItemContainer<_> =
            vec![Box::pin(yield_now()), Box::pin(yield_now())].into();
        assert!(container.add(yield_now()).is_ok());
        assert!(container.add(yield_now()).is_ok());
        let shared: Shared<_> = container.into();
        assert_eq!(shared.poll_all(), 2);
        assert_eq!(shared.poll_all(), 0);
    }
}
