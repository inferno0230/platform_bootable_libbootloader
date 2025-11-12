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

use zerocopy::Ref;

pub use liblp_bindgen::{
    LpMetadataExtent, LpMetadataGeometry, LpMetadataHeader, LpMetadataPartition,
    LpMetadataPartitionGroup, LP_METADATA_GEOMETRY_MAGIC, LP_METADATA_GEOMETRY_SIZE,
    LP_METADATA_HEADER_MAGIC, LP_PARTITION_RESERVED_BYTES,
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
}

fn get_primary_metadata_offset() -> usize {
    get_primary_geometry_offset() + LP_METADATA_GEOMETRY_SIZE as usize * 2
}

fn get_primary_geometry_offset() -> usize {
    LP_PARTITION_RESERVED_BYTES as usize
}

fn get_backup_metadata_offset(geometry: LpMetadataGeometry) -> usize {
    get_primary_metadata_offset() + (geometry.metadata_max_size * geometry.metadata_slot_count) as usize
}

pub fn parse(buffer: &[u8]) -> Result<LpMetadata<&[u8]>, LiblpError> {
    // The format is described as: first LP_PARTITION_RESERVED_BYTES are zero,
    // followed by LpMetadataGeometry.
    let geometry_offset = get_primary_geometry_offset();
    let (geometry, _) = Ref::<_, LpMetadataGeometry>::from_prefix(
        buffer.get(geometry_offset..).ok_or(LiblpError::BufferTooSmall)?,
    )
    .map_err(|_| LiblpError::BufferTooSmall)?;

    if geometry.magic != LP_METADATA_GEOMETRY_MAGIC {
        return Err(LiblpError::InvalidMagic);
    }

    // The LpMetadataHeader is located at a specific offset.
    let metadata_offset = get_primary_metadata_offset();

    let (metadata, _) = Ref::<_, LpMetadataHeader>::from_prefix(
        buffer.get(metadata_offset..).ok_or(LiblpError::BufferTooSmall)?,
    )
    .map_err(|_| LiblpError::BufferTooSmall)?;

    if metadata.magic != LP_METADATA_HEADER_MAGIC {
        return Err(LiblpError::InvalidMagic);
    }

    let table_start = metadata_offset + metadata.header_size as usize;
    let tables_buffer = buffer.get(table_start..).ok_or(LiblpError::BufferTooSmall)?;
    if tables_buffer.len() < metadata.tables_size as usize {
        return Err(LiblpError::BufferTooSmall);
    }

    let partitions_desc = metadata.partitions;
    let partitions: Ref<_, [LpMetadataPartition]> = Ref::from_prefix_with_elems(
        tables_buffer.get(partitions_desc.offset as usize..).ok_or(LiblpError::BufferTooSmall)?,
        partitions_desc.num_entries as usize,
    )
    .map_err(|_| LiblpError::BufferTooSmall)?
    .0;

    let extents_desc = &metadata.extents;
    let extents: Ref<_, [LpMetadataExtent]> = Ref::from_prefix_with_elems(
        tables_buffer.get(extents_desc.offset as usize..).ok_or(LiblpError::BufferTooSmall)?,
        extents_desc.num_entries as usize,
    )
    .map_err(|_| LiblpError::BufferTooSmall)?
    .0;

    let groups_desc = &metadata.groups;
    let groups: Ref<_, [LpMetadataPartitionGroup]> = Ref::from_prefix_with_elems(
        tables_buffer.get(groups_desc.offset as usize..).ok_or(LiblpError::BufferTooSmall)?,
        groups_desc.num_entries as usize,
    )
    .map_err(|_| LiblpError::BufferTooSmall)?
    .0;
    Ok(LpMetadata { geometry, metadata, partitions, extents, groups })
}
