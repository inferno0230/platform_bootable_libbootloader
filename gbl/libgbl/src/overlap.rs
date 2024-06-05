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

//! Helper functions to verify image buffers

use core::mem;

/// Check if provided buffers overlap in any way.
///
/// Note that zero length buffer is considered to contain no elements.
/// And would not overlap with any other buffer.
///
/// # Args
///
/// * `buffers`: slice of buffers to verify
///
/// # Returns
///
/// * true: if any of the buffers have common elements
/// * false: if there are no common elements in buffers
pub fn is_overlap(buffers: &[&[u8]]) -> bool {
    // Compare each with each since we can't use alloc and sort buffers.
    // Since the number of buffers we expect is not big, O(n^2) complexity will do.
    for (i, buf_a) in buffers.iter().enumerate() {
        for buf_b in &buffers[i + 1..] {
            if buf_a.is_empty() || buf_b.is_empty() {
                continue;
            }

            // Get 'start' and 'end' element address to compare in tuple: (start, end)
            let mut a = (buf_a.as_ptr(), buf_a.last_chunk::<1>().unwrap().as_ptr());
            let mut b = (buf_b.as_ptr(), buf_b.last_chunk::<1>().unwrap().as_ptr());
            // Make sure 'a' is on the left from the 'b'
            if a.0 > b.0 {
                mem::swap(&mut a, &mut b);
            }
            // Check if a.end is on the right from the b.start
            if a.1 >= b.0 {
                return true;
            }
        }
    }

    return false;
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::slice::from_raw_parts;
    use itertools::Itertools;

    // Create slice [first; last] in unsafe way.
    // If last < first then return 0 length slice.
    fn get_range(first: usize, last: usize) -> &'static [u8] {
        if first <= last {
            unsafe { from_raw_parts(first as *const u8, last - first + 1) }
        } else {
            unsafe { from_raw_parts(first as *const u8, 0) }
        }
    }

    // Check if ranges overlap, testing all permutations
    fn check_overlap(ranges_set: &[(usize, usize)]) -> bool {
        ranges_set.iter().permutations(ranges_set.len()).all(|ranges| {
            let ranges_slices: Vec<&[u8]> =
                ranges.iter().map(|&(start, end)| get_range(*start, *end)).collect();
            is_overlap(&ranges_slices)
        })
    }

    // Check if ranges don't overlap, testing all permutations
    fn check_not_overlap(ranges_set: &[(usize, usize)]) -> bool {
        ranges_set.iter().permutations(ranges_set.len()).all(|ranges| {
            let ranges_slices: Vec<&[u8]> =
                ranges.iter().map(|&(start, end)| get_range(*start, *end)).collect();
            !is_overlap(&ranges_slices)
        })
    }

    #[test]
    fn test_is_overlap_false() {
        assert!(check_not_overlap(&[(10, 15), (20, 25), (30, 35)]));
    }

    #[test]
    fn test_is_overlap_true() {
        assert!(check_overlap(&[(10, 19), (15, 25)]));
    }

    #[test]
    fn test_is_overlap_included() {
        assert!(check_overlap(&[(10, 19), (15, 17)]));
    }

    #[test]
    fn test_is_overlap_touching() {
        assert!(check_not_overlap(&[(10, 19), (20, 29), (30, 30)]));
    }

    #[test]
    fn test_is_overlap_last_element() {
        assert!(check_overlap(&[(10, 19), (19, 20)]));
    }

    #[test]
    fn test_is_overlap_short() {
        assert!(check_not_overlap(&[(10, 10), (11, 11), (12, 12)]));
    }

    #[test]
    fn test_is_overlap_empty_slice() {
        assert!(check_not_overlap(&[(10, 0), (10, 0)]));
    }
}
