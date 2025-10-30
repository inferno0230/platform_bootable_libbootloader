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

//! This library provides APIs to work with FIT image.
//!
//! Reference documentation:
//! https://cs.android.com/android/kernel/superproject/+/common-android-mainline:bootable/libbootloader/gbl/docs/gbl_fit.md

#![cfg_attr(not(test), no_std)]

use core::ffi::{c_int, CStr};
use fdt::{Fdt, FdtHeader};
use liberror::{Error, Result};
use safemath::SafeNum;
use zerocopy::{FromBytes, Immutable, IntoBytes, KnownLayout};

/// Standard FIT property names
pub mod std_fit_props {
    use core::ffi::CStr;

    /// compatible property name
    pub const COMPATIBLE: &CStr = c"compatible";
    /// type property name
    pub const TYPE: &CStr = c"type";
    /// fdt property name
    pub const FDT: &CStr = c"fdt";
    /// data property name
    pub const DATA: &CStr = c"data";
    /// data-offset property name
    pub const DATA_OFFSET: &CStr = c"data-offset";
    /// data-size property name
    pub const DATA_SIZE: &CStr = c"data-size";
    /// default configuration property name
    pub const DEFAULT: &CStr = c"default";
}

/// Structure for FIT partition buffer
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Immutable, FromBytes, IntoBytes, KnownLayout)]
pub struct Fit<'a>(&'a [u8]);

impl<'a> Fit<'a> {
    /// Creates Fit wrapping the contents of the buffer
    pub fn from_bytes<'b>(buffer: &'b [u8]) -> Result<Fit<'b>> {
        if FdtHeader::from_bytes_ref(buffer).is_ok() {
            Ok(Fit(buffer))
        } else {
            Err(Error::Other(Some("Not a valid FIT header")))
        }
    }

    /// Get FIT partition buffer from the FIT structure
    pub fn get_slice(&self) -> Result<&[u8]> {
        Ok(self.0)
    }

    /// Return the FDT header for the FIT FDT
    pub fn fit_header_ref(&self) -> Result<&FdtHeader> {
        let buffer: &[u8] = self.0;
        FdtHeader::from_bytes_ref(buffer)
    }

    /// Return a FDT wrapper for the FIT FDT
    pub fn get_fit_fdt(&self) -> Result<Fdt<&'a [u8]>> {
        let fit_buf = self.0;
        let fit_size = self.fit_header_ref().unwrap().totalsize();
        let fit_fdt_buffer = fit_buf.get(0..fit_size).unwrap();
        Fdt::new(fit_fdt_buffer)
    }

    /// Return metadata buffer if reference to metadata payload is present in the FIT FDT
    pub fn get_metadata_buffer<'c>(
        fit_fdt: &Fdt<&'c [u8]>,
        image: &'c [u8],
    ) -> Result<Option<&'c [u8]>> {
        // If present, reference to the metadata must be present in the first sub-node under
        // "images" node
        let fit_first_node =
            fit_fdt.get_first_subnode(fit_fdt.find_node("/images").unwrap().try_into()?).unwrap();
        let type_prop = CStr::from_bytes_with_nul(
            fit_fdt
                .get_property_by_offset(fit_first_node.try_into()?, std_fit_props::TYPE)
                .unwrap(),
        )
        .unwrap()
        .to_str()
        .unwrap();

        let metadata_buffer: &[u8];
        let fit_size = fit_fdt.header_ref()?.totalsize();

        // Metadata sub-node must contain "type" property which set to "metadata"
        match type_prop {
            "metadata" => {
                // Check if the metadata payload is present in the FIT FDT itself.
                // If not, check if the metadata payload is present at the data-offset mentioned
                // in the FIT FDT.
                match fit_fdt
                    .get_property_by_offset(fit_first_node.try_into()?, std_fit_props::DATA)
                {
                    Ok(prop) => {
                        metadata_buffer = prop;
                        Ok(Some(metadata_buffer))
                    }
                    _ => {
                        // Get metadata offset wrt the position from FIT FDT
                        let metadata_offset = fit_fdt.get_property_by_offset(
                            fit_first_node.try_into()?,
                            std_fit_props::DATA_OFFSET,
                        )?;

                        // Calculate actual metadata offset in the complete FIT image buffer
                        let actual_metadata_offset = (SafeNum::from(fit_size))
                            + (SafeNum::from(u32::from_be_bytes(
                                metadata_offset
                                    .try_into()
                                    .map_err(|_| Error::Other(Some("not a u32 value")))?,
                            )));

                        let metadata_size = u32::from_be_bytes(
                            fit_fdt
                                .get_property_by_offset(
                                    fit_first_node.try_into()?,
                                    std_fit_props::DATA_SIZE,
                                )?
                                .try_into()
                                .map_err(|_| Error::Other(Some("not a u32 value")))?,
                        );

                        metadata_buffer = image
                            .get(
                                (SafeNum::from(actual_metadata_offset).try_into()?)
                                    ..(SafeNum::from(actual_metadata_offset)
                                        + SafeNum::from(metadata_size))
                                    .try_into()?,
                            )
                            .unwrap();
                        Ok(Some(metadata_buffer))
                    }
                }
            }
            _ => Ok(None),
        }
    }

    /// Return offset for FIT default configuration node in FIT FDT
    pub fn get_default_configuration_offset(fit_fdt: &Fdt<&[u8]>) -> Result<c_int> {
        let configurations_path: &CStr = c"/configurations/";
        let default_string = CStr::from_bytes_with_nul(
            fit_fdt.get_property("/configurations", std_fit_props::DEFAULT)?,
        )
        .unwrap();
        fit_fdt.find_node(core::str::from_utf8(
            [configurations_path.to_bytes(), default_string.to_bytes()].concat().as_slice(),
        )?)
    }

    /// Return image offset in FIT FDT
    pub fn get_image_by_node_path<'c>(path: &str, image: &'c [u8]) -> Result<&'c [u8]> {
        let fit_struct = Fit::from_bytes(image)?;
        let fit_fdt = fit_struct.get_fit_fdt()?;
        Ok(Fit::get_image_at_offset(fit_fdt.find_node(path)?, image, fit_fdt)?)
    }

    /// Return image buffer given the offset of the image node in FIT FDT
    fn get_image_at_offset<'c>(
        node_offset: i32,
        image: &'c [u8],
        fit_fdt: Fdt<&'c [u8]>,
    ) -> Result<&'c [u8]> {
        let image_buffer: &[u8];
        let fit_size = fit_fdt.header_ref()?.totalsize();

        match fit_fdt.get_property_by_offset(node_offset.try_into()?, std_fit_props::DATA) {
            Ok(prop) => {
                image_buffer = prop;
                Ok(image_buffer)
            }
            _ => {
                //Get image offset wrt the position from FIT FDT
                let image_offset = fit_fdt
                    .get_property_by_offset(node_offset.try_into()?, std_fit_props::DATA_OFFSET)?;

                // Calculate actual image offset in the complete FIT image buffer
                let actual_image_offset = fit_size as u32
                    + u32::from_be_bytes(
                        image_offset
                            .try_into()
                            .map_err(|_| Error::Other(Some("not a u32 value")))?,
                    );

                let image_size = u32::from_be_bytes(
                    fit_fdt
                        .get_property_by_offset(node_offset.try_into()?, std_fit_props::DATA_SIZE)?
                        .try_into()
                        .map_err(|_| Error::Other(Some("not a u32 value")))?,
                );

                image_buffer = image
                    .get(
                        (actual_image_offset as usize)
                            ..(actual_image_offset as usize + image_size as usize),
                    )
                    .ok_or(Error::Other(Some("Invalid image slice bounds")))?;

                Ok(image_buffer)
            }
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_read_fit_image() {
        let fit_data = include_bytes!("../test/data/fit.img");
        let mut aligned = vec![0u8; fit_data.len()];
        aligned.copy_from_slice(fit_data);
        let fit_buf = aligned.as_slice();

        let fit_image = Fit::from_bytes(fit_buf).unwrap();
        let fit_header = fit_image.fit_header_ref();
        let fit_size = fit_header.unwrap().totalsize();

        assert_eq!(fit_buf, fit_image.get_slice().unwrap());
        assert_eq!(
            FdtHeader::from_bytes_ref(fit_buf),
            FdtHeader::from_bytes_ref(fit_image.get_slice().unwrap())
        );
        assert_eq!(fit_size, 1120);
    }

    #[test]
    fn test_invalid_fit_image() {
        let fit_data = include_bytes!("../test/data/zeros.img");
        let mut aligned = vec![0u8; fit_data.len()];
        aligned.copy_from_slice(fit_data);
        let fit_buf = aligned.as_slice();

        assert!(Fit::from_bytes(fit_buf).is_err());
    }

    #[test]
    fn test_get_metadata_buffer() {
        let fit_data = include_bytes!("../test/data/fit.img");
        let mut aligned = vec![0u8; fit_data.len()];
        aligned.copy_from_slice(fit_data);
        let fit_buf = aligned.as_slice();

        let fit_image = Fit::from_bytes(fit_buf).unwrap();
        let fit_fdt = fit_image.get_fit_fdt().unwrap();
        let metadata_buffer = match Fit::get_metadata_buffer(&fit_fdt, fit_data) {
            Ok(Some(buffer)) => buffer,
            _ => &[],
        };

        assert_ne!(metadata_buffer, &[]);
    }

    #[test]
    fn test_fit_with_no_metadata() {
        let fit_data = include_bytes!("../test/data/fit_with_no_metadata.img");
        let mut aligned = vec![0u8; fit_data.len()];
        aligned.copy_from_slice(fit_data);
        let fit_buf = aligned.as_slice();

        let fit_image = Fit::from_bytes(fit_buf).unwrap();
        let fit_fdt = fit_image.get_fit_fdt().unwrap();
        let metadata_buffer = Fit::get_metadata_buffer(&fit_fdt, fit_data);

        assert_eq!(metadata_buffer, Ok(None));
    }

    #[test]
    fn test_fit_with_invalid_metadata_type() {
        let fit_data = include_bytes!("../test/data/fit_with_invalid_metadata_type.img");
        let mut aligned = vec![0u8; fit_data.len()];
        aligned.copy_from_slice(fit_data);
        let fit_buf = aligned.as_slice();

        let fit_image = Fit::from_bytes(fit_buf).unwrap();
        let fit_fdt = fit_image.get_fit_fdt().unwrap();
        let metadata_buffer = Fit::get_metadata_buffer(&fit_fdt, fit_data);

        assert_eq!(metadata_buffer, Ok(None));
    }

    #[test]
    fn test_fit_with_invalid_metadata_position() {
        let fit_data = include_bytes!("../test/data/fit_with_invalid_metadata_position.img");
        let mut aligned = vec![0u8; fit_data.len()];
        aligned.copy_from_slice(fit_data);
        let fit_buf = aligned.as_slice();

        let fit_image = Fit::from_bytes(fit_buf).unwrap();
        let fit_fdt = fit_image.get_fit_fdt().unwrap();
        let metadata_buffer = Fit::get_metadata_buffer(&fit_fdt, fit_data);

        assert_eq!(metadata_buffer, Ok(None));
    }

    #[test]
    fn test_default_configuration() {
        let fit_data = include_bytes!("../test/data/fit_with_default_option.img");

        let mut aligned = vec![0u8; fit_data.len()];
        aligned.copy_from_slice(fit_data);
        let fit_buf = aligned.as_slice();

        let fit_image = Fit::from_bytes(fit_buf).unwrap();
        let fit_fdt = fit_image.get_fit_fdt().unwrap();

        let default_configuration_offset = Fit::get_default_configuration_offset(&fit_fdt).unwrap();

        assert_eq!(
            CStr::from_bytes_with_nul(
                fit_fdt
                    .get_property_by_offset(
                        default_configuration_offset.try_into().unwrap(),
                        c"description"
                    )
                    .unwrap()
            )
            .unwrap()
            .to_str()
            .unwrap(),
            "test config-1"
        );
    }

    #[test]
    fn test_no_default_configuration() {
        let fit_data = include_bytes!("../test/data/fit.img");

        let mut aligned = vec![0u8; fit_data.len()];
        aligned.copy_from_slice(fit_data);

        let fit_buf = aligned.as_slice();

        let fit_image = Fit::from_bytes(fit_buf).unwrap();
        let fit_fdt = fit_image.get_fit_fdt().unwrap();

        assert!(Fit::get_default_configuration_offset(&fit_fdt).is_err());
    }

    #[test]
    fn test_get_image_by_node_path_embedded_payload() {
        let fit_data = include_bytes!("../test/data/fit_embedded_payload.img");
        let mut aligned = vec![0u8; fit_data.len()];
        aligned.copy_from_slice(fit_data);
        let fit_buffer = aligned.as_slice();
        let fdt_image_from_fit = Fit::get_image_by_node_path("/images/fdt-2", fit_buffer).unwrap();

        let fdt2_image_data = include_bytes!("../test/data/platform-2.dtb");
        let mut aligned = vec![0u8; fdt2_image_data.len()];
        aligned.copy_from_slice(fdt2_image_data);
        let fdt2_image_buffer = aligned.as_slice();

        assert_eq!(fdt2_image_buffer, fdt_image_from_fit);
    }

    #[test]
    fn test_get_image_by_node_path_external_payload() {
        let fit_data = include_bytes!("../test/data/fit.img");
        let mut aligned = vec![0u8; fit_data.len()];
        aligned.copy_from_slice(fit_data);
        let fit_buffer = aligned.as_slice();
        let fdt_image_from_fit = Fit::get_image_by_node_path("/images/fdt-2", fit_buffer).unwrap();

        let fdt2_image_data = include_bytes!("../test/data/platform-2.dtb");
        let mut aligned = vec![0u8; fdt2_image_data.len()];
        aligned.copy_from_slice(fdt2_image_data);
        let fdt2_image_buffer = aligned.as_slice();

        assert_eq!(fdt2_image_buffer, fdt_image_from_fit);
    }
}
