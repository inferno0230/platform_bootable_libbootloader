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

//! GBL build wrapper for the Android boot image library:
//! https://cs.android.com/android/platform/superproject/main/+/main:system/tools/mkbootimg/rust/.

#![cfg_attr(not(test), no_std)]

// use fdt::FdtError;

use core::mem::size_of;

use zerocopy::byteorder::big_endian::U32 as BigEndianU32;
use zerocopy::{AsBytes, FromBytes, FromZeroes, Ref};

/// Libdtboimg error type
#[derive(Debug)]
pub enum DtboError {
    InvalidInput,
}

/// Libdtboimg result type
pub type Result<T> = core::result::Result<T, DtboError>;

/// TODO: migrate to libufdt
#[repr(C)]
#[derive(Debug, Copy, Clone, AsBytes, FromBytes, FromZeroes, PartialEq)]
pub struct BigEndianDtTableHeader {
    /// DT_TABLE_MAGIC
    pub magic: BigEndianU32,
    /// includes dt_table_header + all dt_table_entry and all dtb/dtbo
    pub _total_size: BigEndianU32,
    /// sizeof(dt_table_header)
    pub header_size: BigEndianU32,
    /// sizeof(dt_table_entry)
    pub dt_entry_size: BigEndianU32,
    /// number of dt_table_entry
    pub dt_entry_count: BigEndianU32,
    /// offset to the first dt_table_entry from head of dt_table_header
    pub dt_entries_offset: BigEndianU32,
    /// flash page size we assume
    pub _page_size: BigEndianU32,
    /// DTBO image version, the current version is 0. The version will be
    /// incremented when the dt_table_header struct is updated.
    pub _version: BigEndianU32,
}

/// TODO: migrate to libufdt
#[repr(C)]
#[derive(Debug, Copy, Clone, AsBytes, FromBytes, FromZeroes, PartialEq)]
pub struct BigEndianDtTableEntry {
    /// size of each DT
    pub dt_size: BigEndianU32,
    /// offset from head of dt_table_header
    pub dt_offset: BigEndianU32,
    /// optional, must be zero if unused
    pub _id: BigEndianU32,
    /// optional, must be zero if unused
    pub _rev: BigEndianU32,
    /// optional, must be zero if unused
    pub _custom: [BigEndianU32; 4],
}

/// TODO: migrate to libufdt
impl BigEndianDtTableHeader {
    /// Cast a bytes into a reference of FDT header
    pub fn from_bytes_ref(buffer: &[u8]) -> Result<&BigEndianDtTableHeader> {
        Ok(Ref::<_, BigEndianDtTableHeader>::new_from_prefix(buffer)
            .ok_or_else(|| DtboError::InvalidInput)?
            .0
            .into_ref())
    }
}

/// TODO: migrate to libufdt
impl BigEndianDtTableEntry {
    /// Cast a bytes into a reference of FDT header
    pub fn from_bytes_ref(buffer: &[u8]) -> Result<&BigEndianDtTableEntry> {
        Ok(Ref::<_, BigEndianDtTableEntry>::new_from_prefix(buffer)
            .ok_or_else(|| DtboError::InvalidInput)?
            .0
            .into_ref())
    }
}

pub enum DtboImage<'a> {
    DtboTable(DtboTableImage<'a>),
}

pub struct DtboTableImage<'a> {
    buffer: &'a [u8],
    pub entries_count: usize,
    pub entry_size: usize,
    pub entries_offset: usize,
}

impl<'a> DtboTableImage<'a> {
    pub fn from_bytes(buffer: &'a [u8]) -> Result<DtboTableImage<'a>> {
        let (dtbo_header_buffer, _) = buffer.split_at(size_of::<BigEndianDtTableHeader>());
        let dtbo_header = BigEndianDtTableHeader::from_bytes_ref(dtbo_header_buffer)?;

        Ok(DtboTableImage {
            buffer: buffer,
            entries_count: dtbo_header.dt_entry_count.get().try_into().unwrap(),
            entry_size: dtbo_header.dt_entry_size.get().try_into().unwrap(),
            entries_offset: dtbo_header.dt_entries_offset.get().try_into().unwrap(),
        })
    }

    pub fn get_nth_dtb(&self, n: usize) -> Result<&'a [u8]> {
        let entry = self.get_nth_entry(n)?;

        let dtb_size = entry.dt_size.get() as usize;
        let dtb_start = entry.dt_offset.get() as usize;
        let dtb_end = dtb_start + dtb_size;

        Ok(&self.buffer[dtb_start..dtb_end])
    }

    fn get_nth_entry(&self, n: usize) -> Result<&BigEndianDtTableEntry> {
        let entry_start = self.entries_offset + n * self.entry_size;
        let entry_end = entry_start + self.entry_size;
        BigEndianDtTableEntry::from_bytes_ref(&self.buffer[entry_start..entry_end])
    }
}
