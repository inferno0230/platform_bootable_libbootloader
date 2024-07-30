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

//! This library provides a dtbo partition representation to use in GBL

#![cfg_attr(not(test), no_std)]

use dttable::DtTableImage;

/// Libdtbo error type
#[derive(Debug)]
pub enum DtboError {
    /// Valid dtbo image format not found
    NotFound,
}

/// Libdtbo result type
pub type Result<T> = core::result::Result<T, DtboError>;

/// Enumiration of all supported dtbo image formats
pub enum DtboImage<'a> {
    /// Dtbo image represented by multidt table structure
    DtboTable(DtTableImage<'a>),
}

impl<'a> DtboImage<'a> {
    /// Detect a proper dtbo image format from passed partition buffer
    pub fn from_bytes(buffer: &'a [u8]) -> Result<DtboImage<'a>> {
        if let Ok(dt_table_image) = DtTableImage::from_bytes(buffer) {
            return Ok(DtboImage::DtboTable(dt_table_image));
        }

        Err(DtboError::NotFound)
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_dtbo_image_table_parsed() {
        let dttable = include_bytes!("../../libdttable/test/dttable.img").to_vec();
        let dtbo = DtboImage::from_bytes(&dttable[..]).unwrap();

        // when added new dtbo image format, this check makes sense
        #[allow(irrefutable_let_patterns)]
        let DtboImage::DtboTable(_) = dtbo
        else {
            panic!("Expected DtboTable image format");
        };
    }

    #[test]
    fn test_failed_to_parse_corrupted_dtbo_image() {
        let dttable = include_bytes!("../../libdttable/test/corrupted_dttable.img").to_vec();

        assert!(
            DtboImage::from_bytes(&dttable[..]).is_err(),
            "Must fail when trying to parse corrupted dtbo image"
        );
    }
}
