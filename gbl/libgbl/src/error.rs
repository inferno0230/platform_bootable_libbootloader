// Copyright 2023, The Android Open Source Project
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

use avb::{DescriptorError, SlotVerifyError};
use core::fmt::{Debug, Display, Formatter};

/// Helper type GBL functions will return.
pub type Result<'a, T> = core::result::Result<T, Error<'a>>;

#[derive(Debug, PartialEq)]
/// Error values that can be returned by function in this library
pub enum Error<'a> {
    /// Generic error
    Error,
    /// Missing all images required to boot system
    MissingImage,
    /// Functionality is not implemented
    NotImplemented,
    /// Internal error
    Internal,
    /// Failed to get descriptor from AvbMeta
    BadAvbDescriptor(DescriptorError),
    /// Avb slot verification failed
    AvbSlotVerifyError(SlotVerifyError<'a>),
}

// Unfortunately thiserror is not available in `no_std` world.
// Thus `Display` implementation is required.
impl<'a> Display for Error<'a> {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        let display = match self {
            Error::Error => format_args!("Generic error"),
            Error::MissingImage => format_args!("Missing image required to boot system"),
            Error::NotImplemented => format_args!("Functionality is not implemented"),
            Error::Internal => format_args!("Internal error"),
            Error::BadAvbDescriptor(error) => format_args!("Failed to get descriptor from AvbMeta"),
            Error::AvbSlotVerifyError(error) => format_args!("Avb slot verification failed"),
        };
        write!(f, "{}", display)
    }
}
