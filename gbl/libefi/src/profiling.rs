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

//! Implement ad-hoc profiling for GBL.

use crate::{efi_println, utils::Timestamp, EfiEntry};
use core::panic::Location;

/// Profiler struct that captures the run time of a function invocation.
/// Intended use is to annotate a function with
/// #[gbl_profile]
pub struct Profiler<'a> {
    start: Timestamp,
    filename: &'static str,
    funcname: &'static str,
    entry: &'a EfiEntry,
}

impl<'a> Profiler<'a> {
    /// Create a new profiler
    #[track_caller]
    pub fn new(entry: &'a EfiEntry, funcname: &'static str) -> Self {
        let filename = Location::caller().file();
        Self {
            start: Timestamp::now(entry),
            filename: filename.strip_prefix("external/gbl/").unwrap_or(filename),
            funcname,
            entry,
        }
    }
}

impl<'a> Drop for Profiler<'a> {
    fn drop(&mut self) {
        let elapsed = self.start.elapsed(self.entry);
        efi_println!(self.entry, "{}:{}: {}", self.filename, self.funcname, elapsed);
    }
}
