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

use arrayvec::ArrayVec;
use core::ffi::CStr;
use fdt::{Fdt, FdtHeader, MAXIMUM_OVERLAYS_TO_APPLY};
use liberror::{Error, Result};
use safemath::SafeNum;
// use zerocopy::{FromBytes, Immutable, IntoBytes, KnownLayout};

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
// #[repr(C)]
// #[derive(Copy, Clone, Debug, PartialEq, Immutable, FromBytes, IntoBytes, KnownLayout)]
pub struct Fit<'a> {
    fdt: Fdt<&'a [u8]>,
    images: &'a [u8],
}

impl<'a> Fit<'a> {
    /// Creates Fit wrapping the contents of the buffer
    pub fn from_bytes(buffer: &'a [u8]) -> Result<Self> {
        let header = FdtHeader::from_bytes_ref(buffer)?;
        let (fdt, images) = buffer.split_at(header.totalsize());
        Ok(Self { fdt: Fdt::new(fdt)?, images })
    }

    /// TODO
    pub fn get_selection_metadata(&self) -> Result<(&[u8], Option<&[u8]>)> {
        // If present, reference to the metadata must be present in the first sub-node under
        // "images" node
        let fit_first_node =
            self.fdt.get_first_subnode(self.fdt.find_node("/images")?.try_into()?)?;
        let type_prop = CStr::from_bytes_with_nul(
            self.fdt.get_property_by_offset(fit_first_node.try_into()?, std_fit_props::TYPE)?,
        )?
        .to_str()?;

        // Metadata sub-node must contain "type" property which set to "metadata"
        match type_prop {
            "metadata" => {
                // Check if the metadata payload is present in the FIT FDT itself.
                // If not, check if the metadata payload is present at the data-offset mentioned
                // in the FIT FDT.
                match self
                    .fdt
                    .get_property_by_offset(fit_first_node.try_into()?, std_fit_props::DATA)
                {
                    Ok(inline_data) => Ok((self.fdt.as_ref(), Some(inline_data))),
                    _ => {
                        // Calculate actual metadata offset in the complete FIT image buffer
                        let metadata_offset = SafeNum::from(u32::from_be_bytes(
                            self.fdt
                                .get_property_by_offset(
                                    fit_first_node.try_into()?,
                                    std_fit_props::DATA_OFFSET,
                                )?
                                .try_into()
                                .map_err(|_| Error::Other(Some("not a u32 value")))?,
                        ));
                        let metadata_size = u32::from_be_bytes(
                            self.fdt
                                .get_property_by_offset(
                                    fit_first_node.try_into()?,
                                    std_fit_props::DATA_SIZE,
                                )?
                                .try_into()
                                .map_err(|_| Error::Other(Some("not a u32 value")))?,
                        );

                        Ok((
                            self.fdt.as_ref(),
                            Some(
                                self.images
                                    .get(
                                        metadata_offset.try_into()?
                                            ..(metadata_offset + metadata_size).try_into()?,
                                    )
                                    .unwrap(),
                            ),
                        ))
                    }
                }
            }
            _ => Ok((self.fdt.as_ref(), None)),
        }
    }

    /// TODO
    pub fn get_selected_configuration(
        &self,
        selected_offset: Option<usize>,
    ) -> Result<(&'a [u8], ArrayVec<&'a [u8], MAXIMUM_OVERLAYS_TO_APPLY>)> {
        let mut base: &[u8] = &[];
        let mut overlays: ArrayVec<&[u8], { MAXIMUM_OVERLAYS_TO_APPLY }> = ArrayVec::new();

        let selected_offset = selected_offset.unwrap_or(self.get_default_configuration_offset()?);

        let image_path: &CStr = c"/images/";
        let fdt_iter = self.fdt.get_property_stringlist(selected_offset, c"fdt")?;
        for (idx, fdt_str) in fdt_iter.enumerate() {
            let fdt_image = self.get_image_by_node_path(
                core::str::from_utf8(
                    [image_path.to_bytes(), fdt_str.to_bytes()].concat().as_slice(),
                )
                .unwrap(),
            )?;

            if idx == 0 {
                base = fdt_image;
                continue;
            }

            overlays.push(fdt_image);
        }

        Ok((base, overlays))
    }

    /// Return offset for FIT default configuration node in FIT FDT
    fn get_default_configuration_offset(&self) -> Result<usize> {
        let configurations_path: &CStr = c"/configurations/";
        let default_string = CStr::from_bytes_with_nul(
            self.fdt.get_property("/configurations", std_fit_props::DEFAULT)?,
        )
        .unwrap();

        self.fdt
            .find_node(
                core::str::from_utf8(
                    [configurations_path.to_bytes(), default_string.to_bytes()].concat().as_slice(),
                )
                .unwrap(),
            )
            .map(|o| o.try_into().unwrap())
    }

    /// Return image offset in FIT FDT
    fn get_image_by_node_path(&self, path: &str) -> Result<&'a [u8]> {
        self.get_image_at_offset(self.fdt.find_node(path)?)
    }

    /// Return image buffer given the offset of the image node in FIT FDT
    fn get_image_at_offset(&self, node_offset: i32) -> Result<&'a [u8]> {
        match self.fdt.get_property_by_offset(node_offset.try_into()?, std_fit_props::DATA) {
            Ok(inline_data) => Ok(inline_data),
            _ => {
                // Calculate actual image offset in the complete FIT image buffer
                let image_offset = SafeNum::from(u32::from_be_bytes(
                    self.fdt
                        .get_property_by_offset(
                            node_offset.try_into()?,
                            std_fit_props::DATA_OFFSET,
                        )?
                        .try_into()
                        .map_err(|_| Error::Other(Some("not a u32 value")))?,
                ));
                let image_size = u32::from_be_bytes(
                    self.fdt
                        .get_property_by_offset(node_offset.try_into()?, std_fit_props::DATA_SIZE)?
                        .try_into()
                        .map_err(|_| Error::Other(Some("not a u32 value")))?,
                );

                self.images
                    .get(image_offset.try_into()?..(image_offset + image_size).try_into()?)
                    .ok_or(Error::Other(Some("Invalid image slice bounds")))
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
        let metadata_buffer = match fit_image.get_metadata_buffer() {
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
        let metadata_buffer = fit_image.get_metadata_buffer();

        assert_eq!(metadata_buffer, Ok(None));
    }

    #[test]
    fn test_fit_with_invalid_metadata_type() {
        let fit_data = include_bytes!("../test/data/fit_with_invalid_metadata_type.img");
        let mut aligned = vec![0u8; fit_data.len()];
        aligned.copy_from_slice(fit_data);
        let fit_buf = aligned.as_slice();

        let fit_image = Fit::from_bytes(fit_buf).unwrap();
        let metadata_buffer = fit_image.get_metadata_buffer();

        assert_eq!(metadata_buffer, Ok(None));
    }

    #[test]
    fn test_fit_with_invalid_metadata_position() {
        let fit_data = include_bytes!("../test/data/fit_with_invalid_metadata_position.img");
        let mut aligned = vec![0u8; fit_data.len()];
        aligned.copy_from_slice(fit_data);
        let fit_buf = aligned.as_slice();

        let fit_image = Fit::from_bytes(fit_buf).unwrap();
        let metadata_buffer = fit_image.get_metadata_buffer();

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
