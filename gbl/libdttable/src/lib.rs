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

//! This library provides a wrapper APIs for libdttable_c
//! https://source.android.com/docs/core/architecture/dto/partitions

#![cfg_attr(not(test), no_std)]

use libdttable_bindgen::{dt_table_entry, dt_table_header, DT_TABLE_MAGIC};

use core::mem::size_of;

use zerocopy::{AsBytes, FromBytes, FromZeroes, Ref};

/// Libdttable error type
#[derive(Debug)]
pub enum DtTableError {
    InvalidInput,
    NotFound,
}

/// Libdttable result type
pub type Result<T> = core::result::Result<T, DtTableError>;

/// Rust wrapper for the dt table header
#[repr(transparent)]
#[derive(Debug, Copy, Clone, AsBytes, FromBytes, FromZeroes, PartialEq)]
struct DtTableHeader(dt_table_header);

impl DtTableHeader {
    /// Cast bytes into a reference of dt table header
    fn from_bytes_ref(buffer: &[u8]) -> Result<&DtTableHeader> {
        Ok(Ref::<_, DtTableHeader>::new_from_prefix(buffer)
            .ok_or_else(|| DtTableError::InvalidInput)?
            .0
            .into_ref())
    }

    /// Get magic handling the bytes order
    fn magic(self) -> u32 {
        u32::from_be(self.0.magic)
    }

    /// Get dt_entry_count handling the bytes order
    fn dt_entry_count(self) -> u32 {
        u32::from_be(self.0.dt_entry_count)
    }

    /// Get dt_entry_size handling the bytes order
    fn dt_entry_size(self) -> u32 {
        u32::from_be(self.0.dt_entry_size)
    }

    /// Get dt_entries_offset handling the bytes order
    fn dt_entries_offset(self) -> u32 {
        u32::from_be(self.0.dt_entries_offset)
    }
}

/// Rust wrapper for the dt table entry
#[repr(transparent)]
#[derive(Debug, Copy, Clone, AsBytes, FromBytes, FromZeroes, PartialEq)]
struct DtTableHeaderEntry(dt_table_entry);

impl DtTableHeaderEntry {
    /// Cast bytes into a reference of dt table entry
    fn from_bytes_ref(buffer: &[u8]) -> Result<&DtTableHeaderEntry> {
        Ok(Ref::<_, DtTableHeaderEntry>::new_from_prefix(buffer)
            .ok_or_else(|| DtTableError::InvalidInput)?
            .0
            .into_ref())
    }

    /// Get id handling the bytes order
    fn id(self) -> u32 {
        u32::from_be(self.0.id)
    }

    /// Get rev handling the bytes order
    fn rev(self) -> u32 {
        u32::from_be(self.0.rev)
    }

    /// Get dt_size handling the bytes order
    fn dt_size(self) -> u32 {
        u32::from_be(self.0.dt_size)
    }

    /// Get dt_offset handling the bytes order
    fn dt_offset(self) -> u32 {
        u32::from_be(self.0.dt_offset)
    }
}

/// Device tree blob obtained from multidt table image
pub struct DtTableEntry<'a> {
    pub id: u32,
    pub rev: u32,
    pub dtb: &'a [u8],
}

/// Represents entier multidt table image
pub struct DtTableImage<'a> {
    buffer: &'a [u8],
    header: &'a DtTableHeader,
}

impl<'a> DtTableImage<'a> {
    /// Verify and parse passed buffer following multidt table structure
    pub fn from_bytes(buffer: &'a [u8]) -> Result<DtTableImage<'a>> {
        if buffer.len() < size_of::<DtTableHeader>() {
            return Err(DtTableError::InvalidInput);
        }

        let (dtbo_header_buffer, _) = buffer.split_at(size_of::<DtTableHeader>());
        let dtbo_header = DtTableHeader::from_bytes_ref(dtbo_header_buffer)?;

        if dtbo_header.magic() != DT_TABLE_MAGIC {
            return Err(DtTableError::InvalidInput);
        }

        Ok(DtTableImage { buffer: buffer, header: dtbo_header })
    }

    /// Get amount of presented dt entries in the multidt table image
    pub fn entries_count(&self) -> u32 {
        self.header.dt_entry_count()
    }

    /// Get nth dtb buffer with multidt table structure metadata
    pub fn nth_entry(&self, n: usize) -> Result<DtTableEntry<'a>> {
        let entry = self.nth_entry_header(n)?;

        let dtb_size = entry.dt_size() as usize;
        let dtb_start = entry.dt_offset() as usize;
        let dtb_end = dtb_start + dtb_size;

        Ok(DtTableEntry { id: entry.id(), rev: entry.rev(), dtb: &self.buffer[dtb_start..dtb_end] })
    }

    /// Get nth multidt table structure entry header
    fn nth_entry_header(&self, n: usize) -> Result<&DtTableHeaderEntry> {
        let entry_size = self.header.dt_entry_size() as usize;
        let entries_offset = self.header.dt_entries_offset() as usize;
        let entry_start = entries_offset + n * entry_size;
        let entry_end = entry_start + entry_size;

        DtTableHeaderEntry::from_bytes_ref(&self.buffer[entry_start..entry_end])
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use fdt::Fdt;

    #[test]
    fn test_dt_table_is_parsed() {
        let dttable = include_bytes!("../test/dttable.img").to_vec();
        let table = DtTableImage::from_bytes(&dttable[..]).unwrap();

        assert_eq!(table.entries_count(), 2, "Test data dttable image must have 2 dtb entries");

        let first_entry = table.nth_entry(0).unwrap();
        let second_entry = table.nth_entry(1).unwrap();

        assert_eq!(first_entry.id, 1, "First dttable entry id is incorrect");
        assert_eq!(first_entry.rev, 0, "First dttable entry rev is incorrect");
        assert_eq!(second_entry.id, 2, "Second dttable entry id is incorrect");
        assert_eq!(second_entry.rev, 0, "Second dttable entry rev is incorrect");

        // verify fdt headers are properly parsed
        let _ = Fdt::new(first_entry.dtb).unwrap();
        let _ = Fdt::new(second_entry.dtb).unwrap();
    }

    #[test]
    fn test_failed_to_parse_corrupted_dt_table() {
        let dttable = include_bytes!("../test/corrupted_dttable.img").to_vec();

        assert!(
            DtTableImage::from_bytes(&dttable[..]).is_err(),
            "Must fail when trying to parse corrupted dt table image"
        );
    }
}
