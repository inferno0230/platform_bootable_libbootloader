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

//! This file provides one possible implementation of the sysdeps functions for libufdt.
//! Global allocator is required.

#![no_std]
#![feature(c_variadic)]

use core::ffi::c_char;

/// Noop implementation of dto_print reuqired for libufdt
#[no_mangle]
unsafe extern "C" fn dto_print(_fmt: *const c_char, mut _args: ...) {}
