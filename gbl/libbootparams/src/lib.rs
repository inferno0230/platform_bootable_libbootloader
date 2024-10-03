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

//! Library for constructing kernel bootconfig and commandline. See the following for more details:
//!
//! https://source.android.com/docs/core/architecture/bootloader/implementing-bootconfig#bootloader-changes
//! https://www.kernel.org/doc/html/v4.14/admin-guide/kernel-parameters.html

#![cfg_attr(not(test), no_std)]

/// Module for constructing and working with bootconfig.
pub mod bootconfig;
/// Module for constructing and working with kernel command line.
pub mod commandline;
