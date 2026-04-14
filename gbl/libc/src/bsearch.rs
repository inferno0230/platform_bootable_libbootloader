// Copyright 2026, The Android Open Source Project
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

use core::ffi::{c_int, c_void};

/// C-compatible binary search using Rust's `core::slice::binary_search_by`.
///
/// # Safety
///
/// * `base` must point to an array of `nmemb` elements, each of `size` bytes.
/// * `key` must point to the object being searched for.
/// * `cmp` must be a valid function pointer that can cmp the key with elements in the array.
/// * The memory range `base` to `base + nmemb * size` must be valid for reads.
#[no_mangle]
pub unsafe extern "C" fn bsearch_rust(
    key: *const c_void,
    base: *const c_void,
    nmemb: usize,
    size: usize,
    cmp: unsafe extern "C" fn(*const c_void, *const c_void) -> c_int,
) -> *mut c_void {
    if nmemb == 0 || size == 0 {
        return core::ptr::null_mut();
    }

    // Create a dummy slice of length `nmemb` starting at `base`.
    // We only use the references passed to the closure to calculate indices,
    // we never actually dereference them to read byte values.
    // Since it covers the first `nmemb` bytes, and the actual data covers `nmemb * size` bytes,
    // this slice is entirely within the valid memory region (since `size >= 1`).
    let dummy_slice: &[u8] = unsafe { core::slice::from_raw_parts(base as *const u8, nmemb) };

    let result = dummy_slice.binary_search_by(|probe| {
        // Calculate the index by finding the offset of the probed reference from the base.
        // SAFETY: `probe` is a reference within `dummy_slice`, which is derived from `base`.
        // Both pointers are within the same allocated object.
        let idx = unsafe { (probe as *const u8).offset_from(base as *const u8) } as usize;

        // Calculate the actual pointer to the element of size `size`.
        let element_ptr = unsafe { (base as *const u8).add(idx * size) };

        // Call the C comparator.
        // SAFETY: `cmp` is assumed to be a valid function pointer.
        let cmp = unsafe { cmp(key, element_ptr as *const c_void) };

        if cmp < 0 {
            core::cmp::Ordering::Greater
        } else if cmp > 0 {
            core::cmp::Ordering::Less
        } else {
            core::cmp::Ordering::Equal
        }
    });

    match result {
        Ok(idx) => unsafe { (base as *const u8).add(idx * size) as *mut c_void },
        Err(_) => core::ptr::null_mut(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ffi::c_int;
    use core::mem::size_of;

    unsafe extern "C" fn cmp_int(a: *const c_void, b: *const c_void) -> c_int {
        unsafe {
            let a_val = *(a as *const i32);
            let b_val = *(b as *const i32);
            a_val - b_val
        }
    }

    #[allow(dead_code)]
    fn test_bsearch_helper<T>(arr: &[T], key: T) -> *mut std::ffi::c_void {
        // SAFETY: provided arr is valid slice and not NULL
        unsafe {
            bsearch_rust(
                &key as *const T as *const c_void,
                arr.as_ptr() as *const c_void,
                arr.len(),
                size_of::<T>(),
                cmp_int,
            )
        }
    }

    #[test]
    fn test_bsearch_found() {
        let arr = [1, 2, 3, 4, 5];

        let res = test_bsearch_helper(&arr, 1);
        assert!(!res.is_null());
        assert_eq!(unsafe { *(res as *const i32) }, 1);
        assert_eq!(res, unsafe { arr.as_ptr().add(0) as *mut c_void });

        let res = test_bsearch_helper(&arr, 3);
        assert!(!res.is_null());
        assert_eq!(unsafe { *(res as *const i32) }, 3);
        assert_eq!(res, unsafe { arr.as_ptr().add(2) as *mut c_void });

        let res = test_bsearch_helper(&arr, 5);
        assert!(!res.is_null());
        assert_eq!(unsafe { *(res as *const i32) }, 5);
        assert_eq!(res, unsafe { arr.as_ptr().add(4) as *mut c_void });
    }

    #[test]
    fn test_bsearch_not_found() {
        let arr = [1, 2, 4, 5];
        let res = test_bsearch_helper(&arr, 3);
        assert!(res.is_null());
    }

    #[test]
    fn test_bsearch_empty_array() {
        let arr = [];
        let res = test_bsearch_helper(&arr, 1);
        assert!(res.is_null());
    }

    #[test]
    fn test_bsearch_duplicate_elements() {
        let arr = [1, 2, 2, 2, 3];
        let res = test_bsearch_helper(&arr, 2);
        assert!(!res.is_null());
        assert_eq!(unsafe { *(res as *const i32) }, 2);
        let res_addr = res as usize;
        let base_addr = arr.as_ptr() as usize;
        let idx = (res_addr - base_addr) / size_of::<i32>();
        assert!(idx >= 1 && idx <= 3);
    }
}
