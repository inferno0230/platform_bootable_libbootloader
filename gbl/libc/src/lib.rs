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

//! This is the main library file for the `libc` crate.
//! It provides necessary functionalities and interfaces for
//! dealing with system-level operations without using the standard library.

#![no_std]

extern crate libc_allocation;
extern crate libc_internal;

pub use libc_internal::{gbl_free, gbl_malloc, memcmp, memcpy, memset, strcmp, strlen, strncmp};
