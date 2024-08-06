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

#![cfg(not(test))]

use crate::{efi_free, efi_malloc};
use core::ffi::c_void;

/// `avb_malloc_()` requires allocation to be word aligned.
/// `efi_alloc()` implementation guaranties 8byte alignment.
#[no_mangle]
pub extern "C" fn avb_malloc_(size: usize) -> *mut c_void {
    efi_malloc(size) as _
}

/// `free()` counter part for `avb_malloc_`.
/// `ptr` must be allocated with `avb_malloc_()`
#[no_mangle]
pub extern "C" fn avb_free(ptr: *mut c_void) {
    efi_free(ptr as _);
}
