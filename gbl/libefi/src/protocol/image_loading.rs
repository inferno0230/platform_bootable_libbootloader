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
    EFI_STATUS_BUFFER_TOO_SMALL,
};
use core::mem::size_of;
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
pub struct PartitionsList {
    len: usize,
    names_utf16: [GblPartitionName; PARTITIONS_MAX],
}

impl Default for PartitionsList {
    fn default() -> Self {
        Self { len: PARTITIONS_MAX, names_utf16: [Default::default(); PARTITIONS_MAX] }
    }
}

impl PartitionsList {
    pub(crate) fn new(
        len: usize,
        names_utf16: [GblPartitionName; PARTITIONS_MAX],
    ) -> EfiResult<Self> {
        if len > PARTITIONS_MAX {
            return Err(EfiError::from(EFI_STATUS_BAD_BUFFER_SIZE));
        }

        Ok(Self { len, names_utf16 })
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

        for (partition_name, buffer_utf8, res) in itertools::izip!(
            self.names_utf16.iter().take(self.len()),
            buffer.iter_mut(),
            result.iter_mut()
        ) {
            *res = partition_name_to_str(partition_name, buffer_utf8)?;
        }

        Ok(result)
    }

    /// Get UCS2 names slice
    pub fn as_slice(&self) -> &[GblPartitionName] {
        &self.names_utf16[..self.len]
    }
}

fn partition_name_to_str<'a>(
    partition_name: &GblPartitionName,
    utf8: &'a mut [u8],
) -> EfiResult<&'a str> {
    let mut index = 0;
    for c in char::decode_utf16(partition_name.StrUtf16.iter().map(|v| *v))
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
        let mut partition_count: usize = PARTITIONS_MAX;
        let mut partition_names: [GblPartitionName; PARTITIONS_MAX] =
            [Default::default(); PARTITIONS_MAX];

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
                partition_names.as_mut_ptr(),
            )?;
        }

        let partitions_list: PartitionsList =
            PartitionsList::new(partition_count, partition_names)?;

        Ok(partitions_list)
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::{
        protocol::image_loading, test::run_test, DeviceHandle, EfiEntry, EfiStatus,
        EFI_STATUS_INVALID_PARAMETER, EFI_STATUS_SUCCESS,
    };
    use core::{ffi::c_void, ptr::null_mut};

    const UCS2_STR: [u16; 8] = [0x2603, 0x0073, 0x006e, 0x006f, 0x0077, 0x006d, 0x0061, 0x006e];
    const UTF8_STR: &str = "☃snowman";

    fn get_buffer_utf8() -> [[u8; PARTITION_NAME_LEN_U8]; PARTITIONS_MAX] {
        [[0; PARTITION_NAME_LEN_U8]; PARTITIONS_MAX]
    }

    fn get_printable_utf16() -> Vec<u16> {
        (0x0021..0x007e).collect::<Vec<u16>>()
    }

    fn get_printable_string() -> String {
        String::from_utf8((0x21..0x7e).collect::<Vec<u8>>()).unwrap()
    }

    fn get_partitions_names_empty() -> [GblPartitionName; PARTITIONS_MAX] {
        [GblPartitionName { StrUtf16: [0; PARTITION_NAME_LEN_U16] }; PARTITIONS_MAX]
    }

    fn gbl_partition_name_from(name: &[u16]) -> GblPartitionName {
        let mut res: GblPartitionName = Default::default();
        res.StrUtf16[..name.len()].copy_from_slice(name);
        res
    }

    #[test]
    fn test_ucs2_to_utf8() {
        let mut buffer = [0u8; 100];
        // empty string
        assert_eq!(
            partition_name_to_str(&gbl_partition_name_from(&[0x0000]), &mut buffer[..]).unwrap(),
            ""
        );
        assert_eq!(
            partition_name_to_str(&gbl_partition_name_from(&[0x0000]), &mut buffer[..0]).unwrap(),
            ""
        );

        // Special characters
        assert_eq!(
            partition_name_to_str(&gbl_partition_name_from(&UCS2_STR), &mut buffer[..]).unwrap(),
            UTF8_STR
        );

        // Null character in the middle
        assert_eq!(
            partition_name_to_str(
                &gbl_partition_name_from(&[0x006d, 0x0075, 0x0000, 0x0073, 0x0069, 0x0063]),
                &mut buffer[..]
            ),
            Ok("mu")
        );

        // Null character at the end
        assert_eq!(
            partition_name_to_str(
                &gbl_partition_name_from(&[0x006d, 0x0075, 0x0073, 0x0069, 0x0063, 0x0000]),
                &mut buffer[..]
            ),
            Ok("music")
        );

        // exact buffer size
        assert_eq!(
            partition_name_to_str(
                &gbl_partition_name_from(&[0x006d, 0x0075, 0x0073, 0x0069, 0x0063]),
                &mut buffer[..5]
            ),
            Ok("music")
        );
        assert_eq!(
            partition_name_to_str(
                &gbl_partition_name_from(&[0x006d, 0x0075, 0x0000, 0x0073, 0x0069, 0x0063]),
                &mut buffer[..2]
            ),
            Ok("mu")
        );
    }

    #[test]
    fn test_ucs2_to_utf8_small_buffer() {
        let mut buffer = [0u8; 8];
        assert_eq!(
            partition_name_to_str(&gbl_partition_name_from(&UCS2_STR), &mut buffer),
            Err(EfiError::from(EFI_STATUS_BUFFER_TOO_SMALL))
        );
    }

    #[test]
    fn test_partitions_list_too_long() {
        let partition_names = get_partitions_names_empty();
        assert_eq!(
            PartitionsList::new(PARTITIONS_MAX + 1, partition_names),
            Err(EfiError::from(EFI_STATUS_BAD_BUFFER_SIZE))
        );
    }

    #[test]
    fn test_partitions_list_len_less_then_buffer() {
        let mut buffer_utf8 = get_buffer_utf8();
        let mut partition_names = get_partitions_names_empty();
        partition_names[0].StrUtf16[..3].copy_from_slice(&[0x006d, 0x0075, 0x0000]);
        partition_names[1].StrUtf16[..3].copy_from_slice(&[0x0073, 0x0069, 0x0000]);

        let list = PartitionsList::new(1, partition_names).unwrap();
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
        let mut partition_names = get_partitions_names_empty();
        partition_names[0].StrUtf16.copy_from_slice(&printable_utf16[..PARTITION_NAME_LEN_U16]);

        let list = PartitionsList::new(1, partition_names).unwrap();

        let list_str = list.get_strs(&mut buffer_utf8).unwrap();
        assert_eq!(list_str[..list.len()], [&printable_str[..PARTITION_NAME_LEN_U16]]);
    }

    #[test]
    fn test_partitions_list_name_max() {
        let mut buffer_utf8 = get_buffer_utf8();
        let printable_str = get_printable_string();
        let printable_utf16 = get_printable_utf16();

        let partition_names: [GblPartitionName; PARTITIONS_MAX] = (0..PARTITION_NAME_LEN_U16)
            .cycle()
            .take(PARTITIONS_MAX)
            .map(|i| gbl_partition_name_from(&printable_utf16[i..i + PARTITION_NAME_LEN_U16]))
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();

        let expected_strs: Vec<&str> = (0..PARTITION_NAME_LEN_U16)
            .cycle()
            .take(PARTITIONS_MAX)
            .map(|i| &printable_str[i..i + PARTITION_NAME_LEN_U16])
            .collect();

        let list = PartitionsList::new(partition_names.len(), partition_names).unwrap();

        let list_str = list.get_strs(&mut buffer_utf8).unwrap();
        assert_eq!(list_str[..list.len()], expected_strs);
    }

    #[test]
    fn test_partitions_list_empty() {
        let mut buffer_utf8 = get_buffer_utf8();
        let partition_names = get_partitions_names_empty();
        let list = PartitionsList::new(0, partition_names).unwrap();
        assert_eq!(list.len(), 0);
        assert!(list.get_strs(&mut buffer_utf8).is_ok());
    }

    fn generate_protocol<'a, P: ProtocolInfo>(
        efi_entry: &'a EfiEntry,
        proto: &'a mut P::InterfaceType,
    ) -> Protocol<'a, P> {
        // SAFETY:
        // proto is a valid pointer and lasts at least as long as efi_entry.
        unsafe { Protocol::<'a, P>::new(DeviceHandle::new(null_mut()), proto, efi_entry) }
    }

    #[test]
    fn test_proto_get_partitions() {
        extern "C" fn get_verify_partitions(
            _: *mut EfiImageLoadingProtocol,
            number_of_partitions: *mut usize,
            partitions: *mut GblPartitionName,
        ) -> EfiStatus {
            assert!(!partitions.is_null());
            // SAFETY
            // `number_of_partitions` must be valid pointer to usize
            let number_of_partitions = unsafe { number_of_partitions.as_mut() }.unwrap();
            assert!(*number_of_partitions > 0);
            // SAFETY
            // `partitions` must be valid array of size `number_of_partitions`
            let partitions =
                unsafe { core::slice::from_raw_parts_mut(partitions, *number_of_partitions) };
            partitions[0].StrUtf16[..UCS2_STR.len()].copy_from_slice(&UCS2_STR);
            partitions[1].StrUtf16[..UCS2_STR.len() - 1].copy_from_slice(&UCS2_STR[1..]);
            *number_of_partitions = 2;
            EFI_STATUS_SUCCESS
        }

        run_test(|image_handle, systab_ptr| {
            let mut buffer_utf8 = get_buffer_utf8();
            let mut image_loading = EfiImageLoadingProtocol {
                get_buffer: None,
                get_verify_partitions: Some(get_verify_partitions),
                ..Default::default()
            };
            let efi_entry = EfiEntry { image_handle, systab_ptr };
            let protocol = generate_protocol::<image_loading::GblImageLoadingProtocol>(
                &efi_entry,
                &mut image_loading,
            );

            let partitions = protocol.get_verify_partitions().unwrap();
            assert_eq!(partitions.len(), 2);

            let mut char_idx = UTF8_STR.char_indices();
            char_idx.next();
            let (next_char_pos, _) = char_idx.next().unwrap();
            assert_eq!(
                &partitions.get_strs(&mut buffer_utf8).unwrap()[..partitions.len()],
                &[UTF8_STR, &UTF8_STR[next_char_pos..]]
            );
        });
    }

    #[test]
    fn test_proto_get_partitions_empty() {
        extern "C" fn get_verify_partitions(
            _: *mut EfiImageLoadingProtocol,
            number_of_partitions: *mut usize,
            partitions: *mut GblPartitionName,
        ) -> EfiStatus {
            assert!(!partitions.is_null());
            // SAFETY
            // `number_of_partitions` must be valid pointer to usize
            let number_of_partitions = unsafe { number_of_partitions.as_mut() }.unwrap();
            assert!(*number_of_partitions > 0);
            *number_of_partitions = 0;
            EFI_STATUS_SUCCESS
        }

        run_test(|image_handle, systab_ptr| {
            let mut image_loading = EfiImageLoadingProtocol {
                get_buffer: None,
                get_verify_partitions: Some(get_verify_partitions),
                ..Default::default()
            };
            let efi_entry = EfiEntry { image_handle, systab_ptr };
            let protocol = generate_protocol::<image_loading::GblImageLoadingProtocol>(
                &efi_entry,
                &mut image_loading,
            );

            let partitions = protocol.get_verify_partitions().unwrap();
            assert_eq!(partitions.len(), 0);
        });
    }

    #[test]
    fn test_proto_get_partitions_error() {
        extern "C" fn get_verify_partitions(
            _: *mut EfiImageLoadingProtocol,
            number_of_partitions: *mut usize,
            partitions: *mut GblPartitionName,
        ) -> EfiStatus {
            assert!(!partitions.is_null());
            // SAFETY
            // `number_of_partitions` must be valid pointer to usize
            let number_of_partitions = unsafe { number_of_partitions.as_mut() }.unwrap();
            assert!(*number_of_partitions > 0);
            EFI_STATUS_BAD_BUFFER_SIZE
        }

        run_test(|image_handle, systab_ptr| {
            let mut image_loading = EfiImageLoadingProtocol {
                get_buffer: None,
                get_verify_partitions: Some(get_verify_partitions),
                ..Default::default()
            };
            let efi_entry = EfiEntry { image_handle, systab_ptr };
            let protocol = generate_protocol::<image_loading::GblImageLoadingProtocol>(
                &efi_entry,
                &mut image_loading,
            );

            assert!(protocol.get_verify_partitions().is_err());
        });
    }

    #[test]
    fn test_proto_get_buffer_error() {
        extern "C" fn get_buffer(
            _: *mut EfiImageLoadingProtocol,
            image_info: *const GblImageInfo,
            buffer: *mut GblImageBuffer,
        ) -> EfiStatus {
            assert!(!image_info.is_null());
            assert!(!buffer.is_null());
            EFI_STATUS_INVALID_PARAMETER
        }

        run_test(|image_handle, systab_ptr| {
            let gbl_image_info: GblImageInfo = Default::default();
            let mut image_loading = EfiImageLoadingProtocol {
                get_buffer: Some(get_buffer),
                get_verify_partitions: None,
                ..Default::default()
            };
            let efi_entry = EfiEntry { image_handle, systab_ptr };
            let protocol = generate_protocol::<image_loading::GblImageLoadingProtocol>(
                &efi_entry,
                &mut image_loading,
            );

            assert!(protocol.get_buffer(&gbl_image_info).is_err());
        });
    }

    #[test]
    fn test_proto_get_buffer_not_provided() {
        extern "C" fn get_buffer(
            _: *mut EfiImageLoadingProtocol,
            image_info: *const GblImageInfo,
            buffer: *mut GblImageBuffer,
        ) -> EfiStatus {
            assert!(!image_info.is_null());
            assert!(!buffer.is_null());
            // SAFETY
            // `buffer` must be valid pointer to `GblImageBuffer`
            let buffer = unsafe { buffer.as_mut() }.unwrap();

            buffer.Memory = null_mut();
            buffer.SizeBytes = 10;

            EFI_STATUS_SUCCESS
        }

        run_test(|image_handle, systab_ptr| {
            let gbl_image_info: GblImageInfo = Default::default();
            let mut image_loading = EfiImageLoadingProtocol {
                get_buffer: Some(get_buffer),
                get_verify_partitions: None,
                ..Default::default()
            };
            let efi_entry = EfiEntry { image_handle, systab_ptr };
            let protocol = generate_protocol::<image_loading::GblImageLoadingProtocol>(
                &efi_entry,
                &mut image_loading,
            );

            let buffer = protocol.get_buffer(&gbl_image_info).unwrap();
            assert_eq!(buffer, None);
        });
    }

    // use std::cell::RefCell;
    // use std::sync::Mutex;
    // static DATA: Mutex<Vec<u8>> = Mutex::new(Vec::with_capacity(100));
    // static mem: Box<[u8; 100]> = Box::new([0; 100]);
    // static mem: *mut u8 = null_mut();
    fn get_memory() -> Box<[u8; 100]> {
        Box::new([0; 100])
    }

    #[test]
    fn test_proto_get_buffer_zero_size() {
        extern "C" fn get_buffer(
            _: *mut EfiImageLoadingProtocol,
            image_info: *const GblImageInfo,
            buffer: *mut GblImageBuffer,
        ) -> EfiStatus {
            assert!(!image_info.is_null());
            assert!(!buffer.is_null());
            // SAFETY
            // `buffer` must be valid pointer to `GblImageBuffer`
            let buffer = unsafe { buffer.as_mut() }.unwrap();

            buffer.Memory = Box::leak(get_memory()).as_mut_ptr() as *mut c_void;
            buffer.SizeBytes = 0;

            EFI_STATUS_SUCCESS
        }

        run_test(|image_handle, systab_ptr| {
            let gbl_image_info: GblImageInfo = Default::default();
            let mut image_loading = EfiImageLoadingProtocol {
                get_buffer: Some(get_buffer),
                get_verify_partitions: None,
                ..Default::default()
            };
            let efi_entry = EfiEntry { image_handle, systab_ptr };
            let protocol = generate_protocol::<image_loading::GblImageLoadingProtocol>(
                &efi_entry,
                &mut image_loading,
            );

            let buffer = protocol.get_buffer(&gbl_image_info).unwrap().unwrap();
            assert!(buffer.is_empty());
        });
    }

    #[test]
    fn test_proto_get_buffer_small() {
        extern "C" fn get_buffer(
            _: *mut EfiImageLoadingProtocol,
            image_info: *const GblImageInfo,
            buffer: *mut GblImageBuffer,
        ) -> EfiStatus {
            assert!(!image_info.is_null());
            // SAFETY
            // `image_info` must be valid pointer to `GblImageInfo`
            let image_info = unsafe { image_info.as_ref() }.unwrap();
            assert!(!buffer.is_null());
            // SAFETY
            // `buffer` must be valid pointer to `GblImageBuffer`
            let buffer = unsafe { buffer.as_mut() }.unwrap();

            buffer.Memory = Box::leak(get_memory()).as_mut_ptr() as *mut c_void;
            buffer.SizeBytes = image_info.SizeBytes - 1;

            EFI_STATUS_SUCCESS
        }

        run_test(|image_handle, systab_ptr| {
            let gbl_image_info: GblImageInfo =
                GblImageInfo { ImageType: [0; PARTITION_NAME_LEN_U16], SizeBytes: 10 };
            let mut image_loading = EfiImageLoadingProtocol {
                get_buffer: Some(get_buffer),
                get_verify_partitions: None,
                ..Default::default()
            };
            let efi_entry = EfiEntry { image_handle, systab_ptr };
            let protocol = generate_protocol::<image_loading::GblImageLoadingProtocol>(
                &efi_entry,
                &mut image_loading,
            );

            let res = protocol.get_buffer(&gbl_image_info);
            assert_eq!(res, Err(EfiError::from(EFI_STATUS_BUFFER_TOO_SMALL)));
        });
    }

    #[test]
    fn test_proto_get_buffer() {
        extern "C" fn get_buffer(
            _: *mut EfiImageLoadingProtocol,
            image_info: *const GblImageInfo,
            buffer: *mut GblImageBuffer,
        ) -> EfiStatus {
            assert!(!image_info.is_null());
            assert!(!buffer.is_null());
            // SAFETY
            // `buffer` must be valid pointer to `GblImageBuffer`
            let buffer = unsafe { buffer.as_mut() }.unwrap();

            let mem = get_memory();
            buffer.SizeBytes = mem.len();
            buffer.Memory = Box::leak(mem).as_mut_ptr() as *mut c_void;

            EFI_STATUS_SUCCESS
        }

        run_test(|image_handle, systab_ptr| {
            let gbl_image_info: GblImageInfo =
                GblImageInfo { ImageType: [0; PARTITION_NAME_LEN_U16], SizeBytes: 100 };
            let mut image_loading = EfiImageLoadingProtocol {
                get_buffer: Some(get_buffer),
                get_verify_partitions: None,
                ..Default::default()
            };
            let efi_entry = EfiEntry { image_handle, systab_ptr };
            let protocol = generate_protocol::<image_loading::GblImageLoadingProtocol>(
                &efi_entry,
                &mut image_loading,
            );

            let buf = protocol.get_buffer(&gbl_image_info).unwrap().unwrap();
            assert_ne!(buf.as_ptr(), null_mut());
            assert_eq!(buf.len(), 100);
        });
    }

    #[test]
    fn test_proto_get_buffer_image_type() {
        const IMAGE_TYPE_STR: &'static str = "test";
        extern "C" fn get_buffer(
            _: *mut EfiImageLoadingProtocol,
            image_info: *const GblImageInfo,
            buffer: *mut GblImageBuffer,
        ) -> EfiStatus {
            assert!(!image_info.is_null());
            // SAFETY
            // `image_info` must be valid pointer to `GblImageInfo`
            let image_info = unsafe { image_info.as_ref() }.unwrap();
            assert!(!buffer.is_null());

            let mut buffer = [0u8; 100];
            assert_eq!(
                partition_name_to_str(
                    &gbl_partition_name_from(&image_info.ImageType),
                    &mut buffer[..]
                )
                .unwrap(),
                IMAGE_TYPE_STR
            );

            EFI_STATUS_SUCCESS
        }

        run_test(|image_handle, systab_ptr| {
            let mut image_type = [0u16; PARTITION_NAME_LEN_U16];
            image_type[..4].copy_from_slice(&IMAGE_TYPE_STR.encode_utf16().collect::<Vec<u16>>());
            let gbl_image_info: GblImageInfo =
                GblImageInfo { ImageType: image_type, SizeBytes: 100 };
            let mut image_loading = EfiImageLoadingProtocol {
                get_buffer: Some(get_buffer),
                get_verify_partitions: None,
                ..Default::default()
            };
            let efi_entry = EfiEntry { image_handle, systab_ptr };
            let protocol = generate_protocol::<image_loading::GblImageLoadingProtocol>(
                &efi_entry,
                &mut image_loading,
            );

            let res = protocol.get_buffer(&gbl_image_info).unwrap();
            assert_eq!(res, None);
        });
    }
}
