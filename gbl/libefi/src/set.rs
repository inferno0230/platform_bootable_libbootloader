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

pub(crate) struct Set<const N: usize, T> {
    count: usize,
    storage: [Option<T>; N],
}

impl<const N: usize, T: Sized + Copy + Ord> Set<N, T> {
    pub const fn new() -> Set<N, T> {
        Set { count: 0, storage: [None; N] }
    }

    pub fn insert(&mut self, val: T) -> bool {
        if self.is_present(val) {
            return true;
        }

        if self.count >= N {
            return false;
        }

        let pos = self.storage[..self.count].partition_point(|a| a.unwrap() < val);

        for i in (pos + 1..self.count).rev() {
            self.storage[i] = self.storage[i - 1]
        }
        self.storage[pos] = Some(val);
        self.count += 1;

        true
    }

    pub fn is_present(&self, val: T) -> bool {
        self.storage[..self.count].binary_search(&Some(val)).is_ok()
    }

    pub fn remove(&mut self, val: T) {
        if let Ok(pos) = self.storage[..self.count].binary_search(&Some(val)) {
            for i in pos..self.count - 1 {
                self.storage[i] = self.storage[i + 1]
            }
            self.storage[self.count - 1] = None;
            self.count = self.count - 1;
        } else {
        }
    }
}
