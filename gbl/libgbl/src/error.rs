// Copyright 2022, The Android Open Source Project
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

//! Error types used in libgbl.

use core::fmt::{Debug, Display, Formatter};

/// Helper type GBL functions will return.
pub type GblResult<T> = Result<T, GblError>;

#[derive(Debug, PartialEq)]
/// Error values that can be returned by function in this library
pub enum GblError {
    /// Generic error
    Error,
    /// Functionality is not implemented
    NotImplemented,
}

// Unfortunately thiserror is not available in `no_std` world.
// Thus `Display` implementation is required.
impl Display for GblError {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        let str = match self {
            GblError::Error => "Generic error",
            GblError::NotImplemented => "Functionality is not implemented",
        };
        write!(f, "{str}")
    }
}
