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

//! This library provides APIs to work with FIT image.
//!
//! Reference documentation:
//! https://cs.android.com/android/kernel/superproject/+/common-android-mainline:bootable/libbootloader/gbl/docs/gbl_fit.md

#![cfg_attr(not(test), no_std)]

use arrayvec::{ArrayString, ArrayVec};
use core::ffi::CStr;
use core::fmt::Write;
use fdt::{Fdt, FdtHeader, MAXIMUM_OVERLAYS_TO_APPLY};
use liberror::{Error, Result};
use safemath::SafeNum;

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
pub struct Fit<'a> {
    fdt: Fdt<&'a [u8]>,
    external_images: &'a [u8],
}

impl<'a> Fit<'a> {
    /// Creates Fit wrapping the contents of the buffer
    pub fn from_bytes(buffer: &'a [u8]) -> Result<Self> {
        let header = FdtHeader::from_bytes_ref(buffer)?;
        let (fdt_buffer, image_buffer) = buffer.split_at(header.totalsize());
        Ok(Self { fdt: Fdt::new(fdt_buffer)?, external_images: image_buffer })
    }

    /// Returns FIT FDT buffer and metadata buffer when reference to metadata
    /// payload is present in the FIT FDT
    pub fn get_fit_selection_metadata(&self) -> Result<(&[u8], Option<&[u8]>)> {
        // If present, reference to the metadata must be present in the first sub-node under
        // "images" node
        let first_images_subnode =
            self.fdt.get_first_subnode_offset(self.fdt.find_node_offset("/images")?)?;
        let type_property = CStr::from_bytes_with_nul(
            self.fdt.get_property_by_offset(first_images_subnode, std_fit_props::TYPE)?,
        )?
        .to_str()?;

        // Metadata sub-node must contain "type" property which is set to "metadata"
        match type_property {
            "metadata" => {
                // Check if the metadata payload is present in the FIT FDT itself.
                // If not, check if the metadata payload is present at the data-offset mentioned
                // in the FIT FDT.
                match self.fdt.get_property_by_offset(first_images_subnode, std_fit_props::DATA) {
                    Ok(embedded_image) => Ok((self.fdt.as_ref(), Some(embedded_image))),
                    _ => {
                        // Calculate metadata offset in the external image buffer
                        let metadata_offset = SafeNum::from(u32::from_be_bytes(
                            self.fdt
                                .get_property_by_offset(
                                    first_images_subnode,
                                    std_fit_props::DATA_OFFSET,
                                )?
                                .try_into()
                                .map_err(|_| Error::Other(Some("not a u32 value")))?,
                        ));

                        let metadata_size = u32::from_be_bytes(
                            self.fdt
                                .get_property_by_offset(
                                    first_images_subnode,
                                    std_fit_props::DATA_SIZE,
                                )?
                                .try_into()
                                .map_err(|_| Error::Other(Some("not a u32 value")))?,
                        );

                        Ok((
                            self.fdt.as_ref(),
                            Some(
                                self.external_images
                                    .get(
                                        (metadata_offset.try_into()?)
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

    /// Get base and overlay devicetrees corresponding to the selected configuration.
    /// Fallback to default configuration in case no configuration is selected.
    pub fn get_devicetrees_from_selected_configuration(
        &self,
        selected_offset: Option<usize>,
    ) -> Result<(&'a [u8], ArrayVec<&'a [u8], MAXIMUM_OVERLAYS_TO_APPLY>)> {
        let mut base: &[u8] = &[];
        let mut overlays: ArrayVec<&[u8], MAXIMUM_OVERLAYS_TO_APPLY> = ArrayVec::new();
        let selected_config = match selected_offset {
            Some(conifguration_offset) => conifguration_offset,
            _ => self.get_default_configuration_offset()?,
        };

        let image_path: &str = "/images/";
        let fdt_iter = self.fdt.get_property_stringlist_by_offset(selected_config, c"fdt")?;
        for (idx, fdt_str) in fdt_iter.enumerate() {
            let mut fdt_path: ArrayString<32> = ArrayString::new();
            write!(fdt_path, "{image_path}{}", fdt_str.to_str()?)?;
            let fdt_image = self.get_image_by_node_path(fdt_path.as_str())?;

            // The first FDT refers to the base devicetree and the remaining FDTs
            // refer to overlay devicetrees.
            // https://fitspec.osfw.foundation/#optional-properties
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
        let configurations_path: &str = "/configurations/";
        let default_string = CStr::from_bytes_with_nul(
            self.fdt.get_property("/configurations", std_fit_props::DEFAULT)?,
        )?
        .to_str()?;

        let mut default_configuration_path: ArrayString<32> = ArrayString::new();
        write!(default_configuration_path, "{configurations_path}{default_string}")?;

        self.fdt
            .find_node_offset(default_configuration_path.as_str())
            .map(|e| e.try_into().unwrap())
    }

    /// Return image offset in FIT FDT
    fn get_image_by_node_path(&self, path: &str) -> Result<&'a [u8]> {
        Fit::get_image_at_offset(self, self.fdt.find_node_offset(path)?.try_into()?)
    }

    /// Return image buffer given the offset of the image node in FIT FDT
    fn get_image_at_offset(&self, node_offset: i32) -> Result<&'a [u8]> {
        match self.fdt.get_property_by_offset(node_offset.try_into()?, std_fit_props::DATA) {
            Ok(embedded_image) => Ok(embedded_image),
            _ => {
                //Get image offset wrt the position from FIT FDT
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

                self.external_images
                    .get((image_offset.try_into()?)..(image_offset + image_size).try_into()?)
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

        const FIT_SIZE: usize = 1304;
        let (_, payload_buf) = fit_buf.split_at(FIT_SIZE);

        let fit_image = Fit::from_bytes(fit_buf).unwrap();
        let fit_header = fit_image.fdt.header_ref();
        let fit_size = fit_header.unwrap().totalsize();

        assert_eq!(payload_buf, fit_image.external_images);
        assert_eq!(
            FdtHeader::from_bytes_ref(payload_buf),
            FdtHeader::from_bytes_ref(fit_image.external_images)
        );
        assert_eq!(fit_size, FIT_SIZE);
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
    fn test_get_fit_selection_metadata() {
        let fit_data = include_bytes!("../test/data/fit.img");
        let mut aligned = vec![0u8; fit_data.len()];
        aligned.copy_from_slice(fit_data);
        let fit_buf = aligned.as_slice();

        let fit_image = Fit::from_bytes(fit_buf).unwrap();
        let (_, metadata) = fit_image.get_fit_selection_metadata().unwrap();
        let metadata_buffer = match metadata {
            Some(buffer) => buffer,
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
        let (_, metadata) = fit_image.get_fit_selection_metadata().unwrap();
        let metadata_buffer = match metadata {
            Some(buffer) => buffer,
            _ => &[],
        };
        assert_eq!(metadata_buffer, &[]);
    }

    #[test]
    fn test_fit_with_invalid_metadata_type() {
        let fit_data = include_bytes!("../test/data/fit_with_invalid_metadata_type.img");
        let mut aligned = vec![0u8; fit_data.len()];
        aligned.copy_from_slice(fit_data);
        let fit_buf = aligned.as_slice();

        let fit_image = Fit::from_bytes(fit_buf).unwrap();
        let (_, metadata) = fit_image.get_fit_selection_metadata().unwrap();
        let metadata_buffer = match metadata {
            Some(buffer) => buffer,
            _ => &[],
        };
        assert_eq!(metadata_buffer, &[]);
    }

    #[test]
    fn test_fit_with_invalid_metadata_position() {
        let fit_data = include_bytes!("../test/data/fit_with_invalid_metadata_position.img");
        let mut aligned = vec![0u8; fit_data.len()];
        aligned.copy_from_slice(fit_data);
        let fit_buf = aligned.as_slice();

        let fit_image = Fit::from_bytes(fit_buf).unwrap();
        let (_, metadata) = fit_image.get_fit_selection_metadata().unwrap();
        let metadata_buffer = match metadata {
            Some(buffer) => buffer,
            _ => &[],
        };
        assert_eq!(metadata_buffer, &[]);
    }

    #[test]
    fn test_default_configuration() {
        let fit_data = include_bytes!("../test/data/fit_with_default_option.img");

        let mut aligned = vec![0u8; fit_data.len()];
        aligned.copy_from_slice(fit_data);
        let fit_buf = aligned.as_slice();

        let fit_image = Fit::from_bytes(fit_buf).unwrap();
        let default_configuration_offset =
            Fit::get_default_configuration_offset(&fit_image).unwrap();

        assert_eq!(
            CStr::from_bytes_with_nul(
                fit_image
                    .fdt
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
        assert!(Fit::get_default_configuration_offset(&fit_image).is_err());
    }

    #[test]
    fn test_get_devicetrees_from_selected_configuration_only_base() {
        let fit_data = include_bytes!("../test/data/fit.img");

        let mut aligned = vec![0u8; fit_data.len()];
        aligned.copy_from_slice(fit_data);

        let fit_buf = aligned.as_slice();
        let fit_image = Fit::from_bytes(fit_buf).unwrap();

        let (base, overlays) = fit_image
            .get_devicetrees_from_selected_configuration(Some(
                fit_image.fdt.find_node_offset("/configurations/config-1").unwrap(),
            ))
            .unwrap();

        let base_fdt_data = include_bytes!("../test/data/platform-1.dtb");
        let mut aligned = vec![0u8; base_fdt_data.len()];
        aligned.copy_from_slice(base_fdt_data);
        let base_fdt_buffer = aligned.as_slice();

        assert!(overlays.is_empty());
        assert_eq!(base_fdt_buffer, base);
    }

    #[test]
    fn test_get_devicetrees_from_selected_configuration() {
        let fit_data = include_bytes!("../test/data/fit.img");

        let mut aligned = vec![0u8; fit_data.len()];
        aligned.copy_from_slice(fit_data);

        let fit_buf = aligned.as_slice();
        let fit_image = Fit::from_bytes(fit_buf).unwrap();

        let (base, overlays) = fit_image
            .get_devicetrees_from_selected_configuration(Some(
                fit_image.fdt.find_node_offset("/configurations/config-5").unwrap(),
            ))
            .unwrap();

        let base_fdt_data = include_bytes!("../test/data/platform-1.dtb");
        let mut aligned = vec![0u8; base_fdt_data.len()];
        aligned.copy_from_slice(base_fdt_data);
        let base_fdt_buffer = aligned.as_slice();

        let overlay1_fdt_data = include_bytes!("../test/data/overlay-1.dtb");
        let mut aligned = vec![0u8; overlay1_fdt_data.len()];
        aligned.copy_from_slice(overlay1_fdt_data);
        let overlay1_fdt_buffer = aligned.as_slice();

        let overlay2_fdt_data = include_bytes!("../test/data/overlay-2.dtb");
        let mut aligned = vec![0u8; overlay2_fdt_data.len()];
        aligned.copy_from_slice(overlay2_fdt_data);
        let overlay2_fdt_buffer = aligned.as_slice();

        let mut overlay_fdt: ArrayVec<&[u8], MAXIMUM_OVERLAYS_TO_APPLY> = ArrayVec::new();
        overlay_fdt.push(overlay1_fdt_buffer);
        overlay_fdt.push(overlay2_fdt_buffer);

        assert!(!overlays.is_empty());
        assert_eq!(base_fdt_buffer, base);
        assert_eq!(overlay_fdt, overlays);
    }

    #[test]
    fn test_get_devicetrees_from_selected_configuration_invalid() {
        let fit_data = include_bytes!("../test/data/fit.img");

        let mut aligned = vec![0u8; fit_data.len()];
        aligned.copy_from_slice(fit_data);

        let fit_buf = aligned.as_slice();
        let fit_image = Fit::from_bytes(fit_buf).unwrap();

        let result = fit_image.get_devicetrees_from_selected_configuration(Some(
            fit_image.fdt.find_node_offset("/configurations/config-6").unwrap(),
        ));

        assert!(result.is_err());
    }

    #[test]
    fn test_get_image_by_node_path_embedded_payload() {
        let fit_data = include_bytes!("../test/data/fit_embedded_payload.img");
        let mut aligned = vec![0u8; fit_data.len()];
        aligned.copy_from_slice(fit_data);
        let fit_buffer = aligned.as_slice();

        let fit_image = Fit::from_bytes(fit_buffer).unwrap();
        let fdt_image_from_fit = fit_image.get_image_by_node_path("/images/fdt-2").unwrap();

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
        let fit_image = Fit::from_bytes(fit_buffer).unwrap();
        let fdt_image_from_fit = fit_image.get_image_by_node_path("/images/fdt-2").unwrap();

        let fdt2_image_data = include_bytes!("../test/data/platform-2.dtb");
        let mut aligned = vec![0u8; fdt2_image_data.len()];
        aligned.copy_from_slice(fdt2_image_data);
        let fdt2_image_buffer = aligned.as_slice();

        assert_eq!(fdt2_image_buffer, fdt_image_from_fit);
    }
}
