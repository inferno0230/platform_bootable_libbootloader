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

//! Rust wrapper for `EFI_IMAGE_LOADING_PROTOCOL`.

extern crate itertools_noalloc;

use crate::defs::{
    EfiGuid, EfiImageLoadingProtocol, GblImageBuffer, GblImageInfo, GblPartitionName,
    EFI_STATUS_NOT_FOUND, PARTITIONS_MAX, PARTITION_NAME_LEN_U16,
};
use crate::protocol::{Protocol, ProtocolInfo};
use crate::{
    efi_call, map_efi_err, EfiError, EfiResult, EFI_STATUS_BAD_BUFFER_SIZE,
    EFI_STATUS_BUFFER_TOO_SMALL, EFI_STATUS_INVALID_PARAMETER,
};
use core::{
    iter::zip,
    mem::size_of,
    ptr::{null, null_mut},
    slice::from_raw_parts,
};
use itertools_noalloc as itertools;

/// GBL_IMAGE_LOADING_PROTOCOL
pub struct GblImageLoadingProtocol;

impl ProtocolInfo for GblImageLoadingProtocol {
    type InterfaceType = EfiImageLoadingProtocol;

    const GUID: EfiGuid =
        EfiGuid::new(0x26f4418b, 0x6cf1, 0x4543, [0x90, 0xbb, 0x55, 0xdd, 0x2c, 0x17, 0x57, 0x9c]);
}

/// Max length of partition name in UTF8 in bytes.
pub const PARTITION_NAME_LEN_U8: usize = size_of::<char>() * PARTITION_NAME_LEN_U16;

/// Structure that represents a list of partitions
#[derive(Debug, PartialEq)]
pub struct PartitionsList<'a> {
    len: usize,
    names_utf16: [&'a [u16]; PARTITIONS_MAX],
}

impl Default for PartitionsList<'_> {
    fn default() -> Self {
        Self { len: 0, names_utf16: [&[]; PARTITIONS_MAX] }
    }
}

impl PartitionsList<'_> {
    // SAFETY:
    // `names` must be valid array of length `len`. And have static lifetime.
    // `names[i]` elements must be valid pointer to `GblPartitionName`. And have static lifetime.
    pub(crate) unsafe fn new(len: usize, names: *const *const GblPartitionName) -> EfiResult<Self> {
        if len > PARTITIONS_MAX {
            return Err(EfiError::from(EFI_STATUS_BAD_BUFFER_SIZE));
        }

        if names.is_null() {
            return Err(EfiError::from(EFI_STATUS_INVALID_PARAMETER));
        }

        // SAFETY:
        // `names` must be valid array of length `len`
        let names = unsafe { from_raw_parts(names, len) };

        let mut partitions_list = Self { len, ..Default::default() };
        for (in_name, out_name) in
            zip(names.iter().take(len), partitions_list.names_utf16.iter_mut())
        {
            if in_name.is_null() {
                return Err(EfiError::from(EFI_STATUS_INVALID_PARAMETER));
            }

            // SAFETY:
            // `names[i]` must be valid pointer to `GblPartitionName` object.
            let in_name =
                unsafe { in_name.as_ref().ok_or(EfiError::from(EFI_STATUS_INVALID_PARAMETER))? };

            *out_name = &in_name.StrUtf16;

            // Make sure slice doesn't go beyond trailing NULL.
            if let Some(null_pos) =
                out_name.iter().position(|&v| v == 0x0000).filter(|&p| p < PARTITION_NAME_LEN_U16)
            {
                *out_name = &out_name[..null_pos]
            }
        }

        Ok(partitions_list)
    }

    /// Length of the PartitionsList.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Decode the UCS2 PartitionsList into an array of strings.
    ///
    /// Buffer must be at least `PartitionsList.len()`. With maximum size PARTITIONS_MAX.
    /// Each buffer element must be big enough to contain UTF8 representation of
    /// PARTITION_NAME_LEN_U16-element UCS2 string. Which would be PARTITION_NAME_LEN_U8 bytes for UTF8.
    ///
    /// Which means safe and maximum buffer required is : [[u8; PARTITION_NAME_LEN_U8]; PARTITIONS_MAX]
    /// And sufficient enough buffer would be: [[u8; PARTITION_NAME_LEN_U8]; PartitionsList.len()]
    ///
    /// * Result
    /// Ok([&str, PARTITIONS_MAX] Only first PartitionsList.len() will contain partitions'
    /// names, and the rest of elements will be "".
    pub fn get_strs<'a>(
        &self,
        buffer: &'a mut [[u8; PARTITION_NAME_LEN_U8]],
    ) -> EfiResult<[&'a str; PARTITIONS_MAX]> {
        if buffer.len() < self.len() {
            return Err(EfiError::from(EFI_STATUS_BUFFER_TOO_SMALL));
        }

        let mut result: [&'a str; PARTITIONS_MAX] = [""; PARTITIONS_MAX];

        for (name_utf16, buffer_utf8, res) in itertools::izip!(
            self.names_utf16.iter().take(self.len()),
            buffer.iter_mut(),
            result.iter_mut()
        ) {
            *res = partition_name_to_str(name_utf16, buffer_utf8)?;
        }

        Ok(result)
    }

    /// Get UCS2 names slice
    pub fn as_slice(&self) -> &[&[u16]] {
        &self.names_utf16[..self.len]
    }
}

fn partition_name_to_str<'a>(ucs2: &[u16], utf8: &'a mut [u8]) -> EfiResult<&'a str> {
    let mut index = 0;
    for c in char::decode_utf16(ucs2.into_iter().map(|v| *v))
        .map(|c_res| c_res.unwrap_or(char::REPLACEMENT_CHARACTER))
        .take_while(|c| *c != '\0')
    {
        if c.len_utf8() <= utf8[index..].len() {
            index += c.encode_utf8(&mut utf8[index..]).len();
        } else {
            return Err(EfiError::from(EFI_STATUS_BUFFER_TOO_SMALL));
        }
    }
    // SAFETY:
    // _unchecked should be OK here since we wrote each utf8 byte ourselves,
    // but it's just an optimization, checked version would be fine also.
    unsafe { Ok(core::str::from_utf8_unchecked(&utf8[..index])) }
}

// Protocol interface wrappers.
impl Protocol<'_, GblImageLoadingProtocol> {
    /// Wrapper of `GBL_IMAGE_LOADING_PROTOCOL.get_buffer()`
    ///
    /// * Return
    /// Ok(Some(&[u8])) if buffer was successfully provided
    /// Ok(None) if buffer was not provided
    /// Err(EfiError::EFI_STATUS_BUFFER_TOO_SMALL) if provided buffer is too small
    /// Err(err) if `err` occurred
    pub fn get_buffer(&self, gbl_image_info: &GblImageInfo) -> EfiResult<Option<&mut [u8]>> {
        let mut gbl_buffer: GblImageBuffer = Default::default();
        // SAFETY:
        // `self.interface()?` guarantees self.interface is non-null and points to a valid object
        // established by `Protocol::new()`.
        // `self.interface` and `gbl_buffer` are input/output parameters, outlive the call and
        // will not be retained.
        unsafe {
            efi_call!(
                self.interface()?.get_buffer,
                self.interface,
                gbl_image_info,
                &mut gbl_buffer
            )?;
        }

        if gbl_buffer.Memory.is_null() {
            return Ok(None);
        }

        if gbl_buffer.SizeBytes < gbl_image_info.SizeBytes {
            return Err(EfiError::from(EFI_STATUS_BUFFER_TOO_SMALL));
        }

        // SAFETY:
        // `gbl_buffer.Memory` is guarantied to be not null (checked before)
        // This protocol is relying on EFI protocol implementation to provide valid buffer pointer
        // to memory region of size `gbl_buffer.SizeBytes`.
        unsafe {
            Ok(Some(core::slice::from_raw_parts_mut(
                gbl_buffer.Memory as *mut u8,
                gbl_buffer.SizeBytes,
            )))
        }
    }

    /// Wrapper of `GBL_IMAGE_LOADING_PROTOCOL.get_verify_partitions()`
    pub fn get_verify_partitions(&self) -> EfiResult<PartitionsList> {
        let mut partition_count: usize = 0;
        let mut partition_names: *const GblPartitionName = null_mut();

        // SAFETY:
        // `self.interface()?` guarantees self.interface is non-null and points to a valid object
        // established by `Protocol::new()`.
        // `self.interface` is input parameter, outlives the call, and will not be retained.
        // `partition_count` must be set to valid length of `partition_names` array after the call.
        // `partition_names` must be valid array of length `partition_count` after the call.
        unsafe {
            efi_call!(
                self.interface()?.get_verify_partitions,
                self.interface,
                &mut partition_count,
                &mut partition_names
            )?;
        }

        // SAFETY:
        // `partition_names` is required to be a valid array of `partition_count` elements.
        // Each element should be valid UCS-2 string of at most PARTITION_NAME_LEN_U16 char16_t elements
        // with NULL terminations. This is UEFI protocol requirement.
        let partitions_list: PartitionsList =
            unsafe { PartitionsList::new(partition_count, &partition_names)? };

        Ok(partitions_list)
    }
}

#[cfg(test)]
mod test {
    use super::*;

    const UCS2_STR: [u16; 7] = [0xD834, 0xDD1E, 0x006d, 0x0075, 0x0073, 0x0069, 0x0063];

    fn get_buffer_utf8() -> [[u8; PARTITION_NAME_LEN_U8]; PARTITIONS_MAX] {
        [[0; PARTITION_NAME_LEN_U8]; PARTITIONS_MAX]
    }

    fn get_printable_utf16() -> Vec<u16> {
        (0x0021..0x007e).collect::<Vec<u16>>()
    }

    fn get_printable_string() -> String {
        String::from_utf8((0x21..0x7e).collect::<Vec<u8>>()).unwrap()
    }

    #[test]
    fn test_ucs2_to_utf8() {
        let mut buffer = [0u8; 100];
        // empty string
        assert_eq!(partition_name_to_str(&[0x0000], &mut buffer[..]).unwrap(), "");
        assert_eq!(partition_name_to_str(&[0x0000], &mut buffer[..0]).unwrap(), "");

        // Special characters
        assert_eq!(partition_name_to_str(&UCS2_STR, &mut buffer[..]).unwrap(), "𝄞music");

        // Null character in the middle
        assert_eq!(
            partition_name_to_str(
                &[0x006d, 0x0075, 0x0000, 0x0073, 0x0069, 0x0063],
                &mut buffer[..]
            ),
            Ok("mu")
        );

        // Null character at the end
        assert_eq!(
            partition_name_to_str(
                &[0x006d, 0x0075, 0x0073, 0x0069, 0x0063, 0x0000],
                &mut buffer[..]
            ),
            Ok("music")
        );

        // exact buffer size
        assert_eq!(
            partition_name_to_str(&[0x006d, 0x0075, 0x0073, 0x0069, 0x0063], &mut buffer[..5]),
            Ok("music")
        );
        assert_eq!(
            partition_name_to_str(
                &[0x006d, 0x0075, 0x0000, 0x0073, 0x0069, 0x0063],
                &mut buffer[..2]
            ),
            Ok("mu")
        );
    }

    #[test]
    fn test_ucs2_to_utf8_small_buffer() {
        let mut buffer = [0u8; 8];
        assert_eq!(
            partition_name_to_str(&UCS2_STR, &mut buffer),
            Err(EfiError::from(EFI_STATUS_BUFFER_TOO_SMALL))
        );
    }

    #[test]
    fn test_partitions_list_too_long() {
        assert_eq!(
            unsafe { PartitionsList::new(PARTITIONS_MAX + 1, null_mut()) },
            Err(EfiError::from(EFI_STATUS_BAD_BUFFER_SIZE))
        );
    }

    fn gbl_partition_name_from(name: &[u16]) -> GblPartitionName {
        let mut res: GblPartitionName = Default::default();
        res.StrUtf16[..name.len()].copy_from_slice(name);
        res
    }

    #[test]
    fn test_partitions_list_len_less_then_buffer() {
        let mut buffer_utf8 = get_buffer_utf8();
        let list = unsafe {
            PartitionsList::new(
                1,
                [
                    &gbl_partition_name_from(&[0x006d, 0x0075, 0x0000]) as *const GblPartitionName,
                    &gbl_partition_name_from(&[0x0073, 0x0069, 0x0000]) as *const GblPartitionName,
                ]
                .as_ptr(),
            )
        }
        .unwrap();
        assert_eq!(list.len(), 1);
        let list_str = list.get_strs(&mut buffer_utf8).unwrap();
        assert_eq!(list_str[..list.len()], ["mu"]);
        assert!(list_str[list.len()..].iter().all(|s| s.is_empty()));
    }

    #[test]
    fn test_partitions_list_name_no_null_max_len() {
        let mut buffer_utf8 = get_buffer_utf8();
        let printable_utf16 = get_printable_utf16();
        let printable_str = get_printable_string();

        let list = unsafe {
            PartitionsList::new(
                1,
                [&gbl_partition_name_from(&printable_utf16[..PARTITION_NAME_LEN_U16])
                    as *const GblPartitionName]
                .as_ptr(),
            )
            .unwrap()
        };

        let list_str = list.get_strs(&mut buffer_utf8).unwrap();
        assert_eq!(list_str[..list.len()], [&printable_str[..PARTITION_NAME_LEN_U16]]);
    }

    #[test]
    fn test_partitions_list_name_max() {
        let mut buffer_utf8 = get_buffer_utf8();
        let printable_str = get_printable_string();
        let printable_utf16 = get_printable_utf16();

        let in_list_store: Vec<GblPartitionName> = (0..PARTITION_NAME_LEN_U16)
            .cycle()
            .take(PARTITIONS_MAX)
            .map(|i| gbl_partition_name_from(&printable_utf16[i..i + PARTITION_NAME_LEN_U16]))
            .collect();
        let in_list: Vec<*const GblPartitionName> =
            in_list_store.iter().map(|a| a as *const GblPartitionName).collect();

        let expected_strs: Vec<&str> = (0..PARTITION_NAME_LEN_U16)
            .cycle()
            .take(PARTITIONS_MAX)
            .map(|i| &printable_str[i..i + PARTITION_NAME_LEN_U16])
            .collect();

        let list = unsafe { PartitionsList::new(in_list.len(), in_list.as_ptr()).unwrap() };

        let list_str = list.get_strs(&mut buffer_utf8).unwrap();
        assert_eq!(list_str[..list.len()], expected_strs);
    }

    #[test]
    fn test_partitions_list_null_str() {
        let list_res = unsafe { PartitionsList::new(1, [null()].as_ptr()) };
        assert!(list_res.is_err());
    }

    #[test]
    fn test_partitions_list_empty() {
        let mut buffer_utf8 = get_buffer_utf8();
        let list = unsafe { PartitionsList::new(0, [].as_ptr()) }.unwrap();
        assert_eq!(list.len(), 0);
        assert!(list.get_strs(&mut buffer_utf8).is_ok());
    }
}
