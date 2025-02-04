// Copyright 2025, The Android Open Source Project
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

//! This library provides printf-compatible implementation
//! https://cplusplus.com/reference/cstdio/printf

use crate::gbl_print;
use core::ffi::{c_char, c_int, CStr};

/// TODO(b/394149272): Currently only format string is printed. Support printing
/// inplaced values as well.
///
/// printf-compatible implementation to be used by 3d party C code.
///
/// # Safety:
///
/// * `fmt` must be valid pointer to null terminated C format string
/// * `_args` only integer and string values are expected to be received
#[no_mangle]
pub unsafe extern "C" fn gbl_printf(fmt: *const c_char, _args: ...) -> c_int {
    if fmt.is_null() {
        return;
    }
    // SAFETY: `fmt` is a valid null terminated string.
    let c_fmt = unsafe { CStr::from_ptr(fmt) };

    if let Ok(rust_fmt) = c_fmt.to_str() {
        // # SAFETY: `gbl_print` is statically linked. `rust_fmt` is a valid
        //   rust string.
        unsafe { gbl_print(&rust_fmt) };
    }
}
