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

#![cfg_attr(not(test), no_std)]
// These are implementations of required C functions, see libavb sysdeps for docs.
#![allow(missing_docs)]

use core::ffi::c_void;
use libc::{gbl_free, gbl_malloc};

/// `avb_malloc_()` requires allocation to be word aligned.
const AVB_MALLOC_ALIGNMENT: usize = 2;

#[no_mangle]
pub extern "C" fn avb_malloc_(size: usize) -> *mut c_void {
    // SAFETY: libavb calls are compatible with libc counterparts, alignment the same as
    // avb_free
    unsafe { gbl_malloc(size, AVB_MALLOC_ALIGNMENT) }
}

#[no_mangle]
pub extern "C" fn avb_free(ptr: *mut c_void) {
    // SAFETY: libavb calls are compatible with libc counterparts, alignment the same as
    // avb_malloc_
    unsafe { gbl_free(ptr, AVB_MALLOC_ALIGNMENT) }
}
