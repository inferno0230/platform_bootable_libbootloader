/*
 * Copyright (C) 2025 The Android Open Source Project
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *      http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

#![no_std]

use zerocopy::ByteSlice;
use zerocopy::Immutable;
use zerocopy::Ref;

pub use liblp_bindgen::{
    LpMetadataExtent, LpMetadataGeometry, LpMetadataHeader, LpMetadataPartition,
    LpMetadataPartitionGroup, LpMetadataTableDescriptor, LP_METADATA_GEOMETRY_MAGIC,
    LP_METADATA_GEOMETRY_SIZE, LP_METADATA_HEADER_MAGIC, LP_PARTITION_RESERVED_BYTES,
};

pub fn get_total_metadata_size(metadata_max_size: u32, max_slots: u32) -> u32 {
    LP_PARTITION_RESERVED_BYTES + (LP_METADATA_GEOMETRY_SIZE + metadata_max_size * max_slots) * 2
}

#[derive(PartialEq, Debug)]
pub struct LpMetadata<Bytes: zerocopy::ByteSlice> {
    pub geometry: Ref<Bytes, LpMetadataGeometry>,
    pub metadata: Ref<Bytes, LpMetadataHeader>,
    pub partitions: Ref<Bytes, [LpMetadataPartition]>,
    pub extents: Ref<Bytes, [LpMetadataExtent]>,
    pub groups: Ref<Bytes, [LpMetadataPartitionGroup]>,
}

#[derive(Debug, PartialEq)]
pub enum LiblpError {
    BufferTooSmall,
    InvalidMagic,
    InvalidHeader,
    InvalidChecksum,
}

fn get_primary_geometry_offset() -> usize {
    LP_PARTITION_RESERVED_BYTES as usize
}

fn get_backup_geometry_offset() -> usize {
    get_primary_geometry_offset() + LP_METADATA_GEOMETRY_SIZE as usize
}

fn get_primary_metadata_offset() -> usize {
    get_backup_geometry_offset() + LP_METADATA_GEOMETRY_SIZE as usize
}

fn get_backup_metadata_offset(metadata_max_size: u32, metadata_slot_count: u32) -> usize {
    get_primary_metadata_offset() + (metadata_max_size * metadata_slot_count) as usize
}

pub trait HashOps {
    fn sha256_init(&mut self);
    fn sha256_update(&mut self, data: &[u8]);
    fn sha256_final(&mut self) -> [u8; 32];
}

fn sha256_bytes(data: &[u8], hasher: &mut impl HashOps) -> [u8; 32] {
    hasher.sha256_init();
    hasher.sha256_update(data);
    hasher.sha256_final()
}

pub fn verify_geometry<T: ByteSlice>(
    geometry: Ref<T, LpMetadataGeometry>,
    hasher: &mut impl HashOps,
) -> Result<(), LiblpError> {
    if geometry.magic != LP_METADATA_GEOMETRY_MAGIC {
        return Err(LiblpError::InvalidMagic);
    }
    if geometry.struct_size as usize != core::mem::size_of::<LpMetadataGeometry>() {
        return Err(LiblpError::InvalidHeader);
    }
    let mut geometry_verify = Ref::read(&geometry);
    geometry_verify.checksum.fill(0);
    let bytes: &[u8; core::mem::size_of::<LpMetadataGeometry>()] =
        zerocopy::transmute_ref!(&geometry_verify);
    let digest = sha256_bytes(bytes, hasher);
    if geometry.checksum != digest {
        return Err(LiblpError::InvalidChecksum);
    }
    Ok(())
}

pub fn verify_metadata<T: ByteSlice>(
    metadata: Ref<T, LpMetadataHeader>,
    hasher: &mut impl HashOps,
) -> Result<(), LiblpError> {
    if metadata.magic != LP_METADATA_HEADER_MAGIC {
        return Err(LiblpError::InvalidMagic);
    }
    if metadata.header_size as usize != core::mem::size_of::<LpMetadataHeader>() {
        return Err(LiblpError::InvalidHeader);
    }
    let mut metadata_verify = Ref::read(&metadata);
    metadata_verify.header_checksum.fill(0);
    let bytes: &[u8; core::mem::size_of::<LpMetadataHeader>()] =
        zerocopy::transmute_ref!(&metadata_verify);
    let digest = sha256_bytes(bytes, hasher);
    if metadata.header_checksum != digest {
        return Err(LiblpError::InvalidChecksum);
    }
    Ok(())
}

pub fn parse_geometry<'a>(
    buffer: &'a [u8],
    hasher: &mut impl HashOps,
) -> Result<Ref<&'a [u8], LpMetadataGeometry>, LiblpError> {
    let geometry_offset = get_primary_geometry_offset();
    let (geometry, _) = Ref::<_, LpMetadataGeometry>::from_prefix(
        buffer.get(geometry_offset..).ok_or(LiblpError::BufferTooSmall)?,
    )
    .map_err(|_| LiblpError::BufferTooSmall)?;

    if verify_geometry(geometry, hasher).is_ok() {
        return Ok(geometry);
    }
    let (backup_geometry, _) = Ref::<_, LpMetadataGeometry>::from_prefix(
        buffer.get(get_backup_geometry_offset()..).ok_or(LiblpError::BufferTooSmall)?,
    )
    .map_err(|_| LiblpError::BufferTooSmall)?;
    verify_geometry(backup_geometry, hasher)?;
    Ok(backup_geometry)
}

pub struct ParseMetadataResult<'a> {
    pub metadata: Ref<&'a [u8], LpMetadataHeader>,
    pub table_buffer: &'a [u8],
}

fn verify_table_checksum<'a>(
    buffer: &'a [u8],
    metadata: Ref<&'a [u8], LpMetadataHeader>,
    metadata_offset: usize,
    hasher: &mut impl HashOps,
) -> Result<&'a [u8], LiblpError> {
    let table_start = metadata_offset + metadata.header_size as usize;
    let table_data = buffer
        .get(table_start..table_start + metadata.tables_size as usize)
        .ok_or(LiblpError::BufferTooSmall)?;
    let digest = sha256_bytes(table_data, hasher);
    if digest != metadata.tables_checksum {
        return Err(LiblpError::InvalidChecksum);
    }
    Ok(table_data)
}

pub fn parse_metadata<'a>(
    buffer: &'a [u8],
    metadata_max_size: u32,
    metadata_slot_count: u32,
    hasher: &mut impl HashOps,
) -> Result<ParseMetadataResult<'a>, LiblpError> {
    let metadata_offset = get_primary_metadata_offset();
    let (metadata, _) = Ref::<_, LpMetadataHeader>::from_prefix(
        buffer.get(metadata_offset..).ok_or(LiblpError::BufferTooSmall)?,
    )
    .map_err(|_| LiblpError::BufferTooSmall)?;

    if verify_metadata(metadata, hasher).is_ok() {
        if let Ok(table_buffer) = verify_table_checksum(buffer, metadata, metadata_offset, hasher) {
            return Ok(ParseMetadataResult { metadata, table_buffer });
        }
    }
    let backup_metadata_offset = get_backup_metadata_offset(metadata_max_size, metadata_slot_count);
    let (backup_metadata, _) = Ref::<_, LpMetadataHeader>::from_prefix(
        buffer.get(backup_metadata_offset..).ok_or(LiblpError::BufferTooSmall)?,
    )
    .map_err(|_| LiblpError::BufferTooSmall)?;
    verify_metadata(backup_metadata, hasher)?;
    let table_buffer =
        verify_table_checksum(buffer, backup_metadata, backup_metadata_offset, hasher)?;
    Ok(ParseMetadataResult { metadata: backup_metadata, table_buffer })
}

fn parse_table<'a, T>(
    all_tables: &'a [u8],
    desc: &LpMetadataTableDescriptor,
) -> Result<Ref<&'a [u8], [T]>, LiblpError>
where
    T: zerocopy::FromBytes,
    T: Immutable,
{
    let table_data = all_tables.get(desc.offset as usize..).ok_or(LiblpError::BufferTooSmall)?;
    let (table, _) = Ref::<_, [T]>::from_prefix_with_elems(table_data, desc.num_entries as usize)
        .map_err(|_| LiblpError::BufferTooSmall)?;
    Ok(table)
}

pub fn parse<'a>(
    buffer: &'a [u8],
    hasher: &mut impl HashOps,
) -> Result<LpMetadata<&'a [u8]>, LiblpError> {
    let geometry = parse_geometry(buffer, hasher)?;

    let ParseMetadataResult { metadata, table_buffer } =
        parse_metadata(buffer, geometry.metadata_max_size, geometry.metadata_slot_count, hasher)?;

    let partitions_desc = &metadata.partitions;
    let partitions: Ref<_, [LpMetadataPartition]> = parse_table(table_buffer, partitions_desc)?;
    let extents_desc = &metadata.extents;
    let extents: Ref<_, [LpMetadataExtent]> = parse_table(table_buffer, extents_desc)?;

    let groups_desc = &metadata.groups;
    let groups: Ref<_, [LpMetadataPartitionGroup]> = parse_table(table_buffer, groups_desc)?;
    Ok(LpMetadata { geometry, metadata, partitions, extents, groups })
}
