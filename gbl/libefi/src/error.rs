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

//! [EfiStatus] wrappers to be more idiomatic Rust.

use crate::{defs::*, EfiResult};

/// EFI error code enumeration.
///
/// This only contains the codes we actually use, in order to keep the conversion logic smaller
/// and faster. Undefined and custom error codes become [EfiError::Other].
///
/// Prefer to construct these objects via [EfiError::make_result()] or
/// [EfiError::make_result_with_buffer_size], to ensure that `EFI_STATUS_SUCCESS` gets translated
/// to `Ok(())`; it doesn't make sense to have an `EfiError` wrapping `EFI_STATUS_SUCCESS`.
#[derive(Debug, PartialEq)]
pub enum EfiError {
    // No `SUCCESS` case, this enum represents errors only.
    InvalidParameter,
    Unsupported,
    BadBufferSize,
    BufferTooSmall(usize),
    NotReady,
    DeviceError,
    OutOfResources,
    VolumeFull,
    NotFound,
    Other(EfiStatus),
}

impl EfiError {
    /// Converts a raw [EfiStatus] to an [EfiResult].
    ///
    /// # Arguments
    /// * `status`: the raw [EfiStatus] code to convert. If [EFI_STATUS_BUFFER_TOO_SMALL] is a
    ///   possible value here, use [make_result_with_buffer_size] instead to embed the required
    ///   buffer size.
    ///
    /// # Returns
    /// An [EfiResult] representation of the input.
    pub fn make_result(status: EfiStatus) -> EfiResult<()> {
        // `EFI_STATUS_BUFFER_TOO_SMALL` should be going through `make_result_with_buffer_size()`
        // instead. Assert in debug mode so we are forced to fix the call site, but if it ever
        // happens on a real device just log a warning, since we may be able to continue without
        // the size information.
        //
        // TODO: would it be better to just eliminate this version and just always force the
        // caller to pass a buffer size?
        if status == EFI_STATUS_BUFFER_TOO_SMALL {
            const ERROR_MESSAGE: &str = "This call site requires `make_result_with_buffer_size()`";
            efi_println!(ERROR_MESSAGE);
            debug_assert!(status != EFI_STATUS_BUFFER_TOO_SMALL, ERROR_MESSAGE);
        }

        Self::make_result_with_buffer_size(status, 0)
    }

    /// Converts a raw [EfiStatus] to an [EfiResult], potentially with a buffer size.
    ///
    /// # Arguments
    /// * `status`: the raw [EfiStatus] code to convert.
    /// * `required_size`: if `status` is [EFI_STATUS_BUFFER_TOO_SMALL] this value will be
    ///   attached to the resulting [EfiError::BufferTooSmall], otherwise this value is ignored.
    ///
    /// # Returns
    /// An [EfiResult] representation of the input.
    pub fn make_result_with_buffer_size(status: EfiStatus, required_size: usize) -> EfiResult<()> {
        match status {
            EFI_STATUS_SUCCESS => Ok(()),
            EFI_STATUS_INVALID_PARAMETER => Err(Self::InvalidParameter),
            EFI_STATUS_UNSUPPORTED => Err(Self::Unsupported),
            EFI_STATUS_BAD_BUFFER_SIZE => Err(Self::BadBufferSize),
            EFI_STATUS_BUFFER_TOO_SMALL => Err(Self::BufferTooSmall(required_size)),
            EFI_STATUS_NOT_READY => Err(Self::NotReady),
            EFI_STATUS_DEVICE_ERROR => Err(Self::DeviceError),
            EFI_STATUS_OUT_OF_RESOURCES => Err(Self::OutOfResources),
            EFI_STATUS_VOLUME_FULL => Err(Self::VolumeFull),
            EFI_STATUS_NOT_FOUND => Err(Self::NotFound),
            e => Err(Self::Other(e)),
        }
    }
}

impl From<EfiError> for EfiStatus {
    fn from(efi_error: EfiError) -> EfiStatus {
        match efi_error {
            EfiError::InvalidParameter => EFI_STATUS_INVALID_PARAMETER,
            EfiError::Unsupported => EFI_STATUS_UNSUPPORTED,
            EfiError::BadBufferSize => EFI_STATUS_BAD_BUFFER_SIZE,
            EfiError::BufferTooSmall(_) => EFI_STATUS_BUFFER_TOO_SMALL,
            EfiError::NotReady => EFI_STATUS_NOT_READY,
            EfiError::DeviceError => EFI_STATUS_DEVICE_ERROR,
            EfiError::OutOfResources => EFI_STATUS_OUT_OF_RESOURCES,
            EfiError::VolumeFull => EFI_STATUS_VOLUME_FULL,
            EfiError::NotFound => EFI_STATUS_NOT_FOUND,
            EfiError::Other(e) => e,
        }
    }
}
