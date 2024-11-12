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

//! EFI specific libc implementations exposed to use in 3d party code.
//! Defined inside of libefi (not GBL libc) to easily make sure it's only
//! included with EFI runtime.

// use printf_compat::{format, output};
// use crate::allocation::internal_efi_entry;
// use core::ffi::c_char;

// /// int dto_print(const char *fmt, ...)
// ///
// /// # Safety
// ///
// /// * `fmt` must be a null-terminated C format string
// /// * `args` must be a valid set of C-style variable arguments
// #[no_mangle]
// pub unsafe extern "C" fn dto_print(fmt: *const c_char, mut args: ...) {
//     // # Safety
//     //
//     // * `fmt` is a valid, null-terminated C format string as expected by `printf_compat`
//     unsafe {
//         format(
//             fmt,
//             args.as_va_list(),
//             output::fmt_write(&mut internal_efi_entry().unwrap().system_table().con_out().unwrap()),
//         )
//     };
// }
