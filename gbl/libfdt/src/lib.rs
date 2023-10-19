// Copyright 2023, The Android Open Source Project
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

//! This library provides APIs for parsing/modifying Flatten Devicde Tree blob.
//!
//! Sepcificiation is at:
//!
//!   https://devicetree-specification.readthedocs.io/en/latest/index.html

#![cfg_attr(not(test), no_std)]

use core::cell::RefCell;
use core::mem::size_of;
use core::ops::Deref;
use zerocopy::{AsBytes, FromBytes, FromZeroes, Ref};

/// Error code for this library.
#[derive(Debug, Copy, Clone)]
pub enum FdtError {
    ArithmeticOverflow,
    BadFormat,
    BufferTooSmall,
}

/// The type of Result used in this library.
pub type Result<T> = core::result::Result<T, FdtError>;

/// Add two usize integers and check overflow
fn add(lhs: usize, rhs: usize) -> Result<usize> {
    lhs.checked_add(rhs).ok_or_else(|| FdtError::ArithmeticOverflow)
}

/// Substract two usize integers and check overflow
fn sub(lhs: usize, rhs: usize) -> Result<usize> {
    lhs.checked_sub(rhs).ok_or_else(|| FdtError::ArithmeticOverflow)
}

/// Returns the round up length according to 4-bytes alignment
fn aligned_u32_boundary(length: usize) -> Result<usize> {
    Ok(add(length, 3)? & !3)
}

/// Convert a value into big-endian u32.
fn to_u32_be<T: TryInto<u32>>(value: T) -> Result<u32> {
    Ok(value.try_into().map_err(|_| FdtError::ArithmeticOverflow)?.to_be())
}

/// A helper for checking and copying data to a given offset of a slice.
fn copy_slice(dst: &mut [u8], off: usize, src: &[u8]) -> Result<()> {
    if add(off, src.len())? > dst.len() {
        return Err(FdtError::BufferTooSmall);
    }
    dst[off..][..src.len()].clone_from_slice(src);
    Ok(())
}

const FDT_MAGIC: u32 = 0xd00dfeed;
const FDT_TOKEN_SIZE: usize = 4;
const FDT_PROPERTY_PAYLOAD_OFFSET: usize = FDT_TOKEN_SIZE + size_of::<PropertyHeader>();

#[repr(C, packed)]
#[derive(Debug, Default, Copy, Clone, AsBytes, FromBytes, FromZeroes)]
pub struct FdtHeader {
    magic: u32,
    total_size: u32,
    off_dt_struct: u32,
    off_dt_strings: u32,
    off_mem_rsvmap: u32,
    version: u32,
    last_comp_version: u32,
    boot_cpuid_phys: u32,
    size_dt_strings: u32,
    size_dt_struct: u32,
}

#[repr(C, packed)]
#[derive(Debug, Default, Copy, Clone, AsBytes, FromBytes, FromZeroes)]
struct PropertyHeader {
    len: u32,
    nameoff: u32,
}

impl PropertyHeader {
    /// Cast a bytes slice into a FdtHeader structure.
    fn from_bytes_mut(bytes: &mut [u8]) -> &mut PropertyHeader {
        Ref::<_, PropertyHeader>::new_from_prefix(bytes).unwrap().0.into_mut()
    }

    /// Cast a bytes slice into a FdtHeader structure.
    fn from_bytes_ref(bytes: &[u8]) -> &PropertyHeader {
        Ref::<_, PropertyHeader>::new_from_prefix(bytes).unwrap().0.into_ref()
    }

    pub fn len(&self) -> u32 {
        u32::from_be(self.len)
    }

    pub fn nameoff(&self) -> u32 {
        u32::from_be(self.nameoff)
    }
}

impl FdtHeader {
    /// Cast a bytes slice into a FdtHeader structure.
    fn from_bytes_mut(bytes: &mut [u8]) -> &mut FdtHeader {
        Ref::<_, FdtHeader>::new_from_prefix(bytes).unwrap().0.into_mut()
    }

    /// Cast a bytes slice into a FdtHeader structure.
    fn from_bytes_ref(bytes: &[u8]) -> &FdtHeader {
        Ref::<_, FdtHeader>::new_from_prefix(bytes).unwrap().0.into_ref()
    }

    pub fn total_size(&self) -> u32 {
        u32::from_be(self.total_size)
    }

    pub fn off_dt_struct(&self) -> u32 {
        u32::from_be(self.off_dt_struct)
    }

    pub fn size_dt_struct(&self) -> u32 {
        u32::from_be(self.size_dt_struct)
    }

    pub fn off_dt_strings(&self) -> u32 {
        u32::from_be(self.off_dt_strings)
    }

    pub fn size_dt_strings(&self) -> u32 {
        u32::from_be(self.size_dt_strings)
    }
}

#[derive(Debug, PartialEq)]
enum TokenType {
    BeginNode,
    EndNode,
    Property,
    Nop,
    End,
    Unknown,
}

// Token code according to Device Tree spec.
const FDT_BEGIN_NODE: u32 = 1;
const FDT_END_NODE: u32 = 2;
const FDT_PROP: u32 = 3;
const FDT_NOP: u32 = 4;
const FDT_END: u32 = 9;

/// An object type representing a Flattened Device Tree.
pub struct Fdt<'a> {
    buffer: &'a mut [u8],
}

impl<'a> Fdt<'a> {
    /// Create an instance of `Fdt` from a given buffer. The buffer must contain a valid FDT.
    pub fn new(buffer: &'a mut [u8]) -> Result<Self> {
        if buffer.len() < 4 || u32::from_be_bytes(buffer[..4].try_into().unwrap()) != FDT_MAGIC {
            return Err(FdtError::BadFormat);
        }
        Ok(Self { buffer })
    }

    /// Create an instance of `Fdt` from a given buffer, with initial FDT given by a raw pointer.
    /// This is used for working with FDT provided by external lower level firmware.
    pub unsafe fn new_init_from_raw_parts(buffer: &'a mut [u8], ptr: *const u8) -> Result<Self> {
        let magic_be = (ptr as *const u32).as_ref();
        if magic_be.is_none() || u32::from_be(*magic_be.unwrap()) != FDT_MAGIC {
            return Err(FdtError::BadFormat);
        }

        let buf = core::slice::from_raw_parts(ptr, size_of::<FdtHeader>());
        let total_size = FdtHeader::from_bytes_ref(buf).total_size();
        let entire = core::slice::from_raw_parts(ptr, total_size as usize);
        if buffer.len() < entire.len() {
            return Err(FdtError::BufferTooSmall);
        }
        buffer[..entire.len()].clone_from_slice(entire);
        Self::new(buffer)
    }

    /// Return a reference to the FDT header.
    pub fn header(&self) -> &FdtHeader {
        FdtHeader::from_bytes_ref(self.buffer)
    }

    /// Check if a node by `path` exists.
    pub fn has_node(&mut self, path: &[&str]) -> Result<bool> {
        Ok(self.get_node(path, false)?.is_some())
    }

    /// Set the property of a node. Property is created if not already exists.
    /// An empty `path` correspond to root node.
    pub fn set_property(&mut self, path: &[&str], prop: &str, value: &[u8]) -> Result<()> {
        let node = self.get_node(path, true)?.unwrap();
        self.set_node_property(node, prop, value)
    }

    /// Get the byte string of a property. If property does not exist, None is returned.
    /// An empty `path` correspond to root node.
    pub fn get_property(&mut self, path: &[&str], prop: &str) -> Result<Option<&[u8]>> {
        match self.get_node(path, false)? {
            Some(node) => match self.get_node_property(node, prop)? {
                Some(pos) => Ok(Some(self.property_bytes(pos)?)),
                _ => Ok(None),
            },
            _ => Ok(None),
        }
    }

    /// Same as `get_property`, but convert the byte string into string.
    pub fn get_property_as_string(&mut self, path: &[&str], prop: &str) -> Result<Option<&str>> {
        match self.get_property(path, prop)? {
            Some(bytes) => Ok(Some(
                core::str::from_utf8(bytes)
                    .map_err(|_| FdtError::BadFormat)?
                    .trim_end_matches('\0'),
            )),
            _ => Ok(None),
        }
    }

    // Following are helper methods.

    /// Get the type of token at position `offset`.
    fn token_type(&self, offset: usize) -> Result<TokenType> {
        if offset >= (self.header().off_dt_struct() + self.header().size_dt_struct()) as usize {
            return Err(FdtError::BadFormat);
        }

        match u32::from_be_bytes(self.buffer[offset..offset + 4].try_into().unwrap()) {
            FDT_BEGIN_NODE => Ok(TokenType::BeginNode),
            FDT_END_NODE => Ok(TokenType::EndNode),
            FDT_PROP => Ok(TokenType::Property),
            FDT_NOP => Ok(TokenType::Nop),
            FDT_END => Ok(TokenType::End),
            _ => Err(FdtError::BadFormat),
        }
    }

    /// Get a null terminated string from bytes at the given offset.
    fn null_terminated_string(&self, offset: usize) -> Result<&str> {
        let pos = self.buffer[offset..]
            .iter()
            .position(|v| *v == 0)
            .ok_or_else(|| FdtError::BadFormat)?;
        Ok(core::str::from_utf8(&self.buffer[offset..offset + pos])
            .map_err(|_| FdtError::BadFormat)?)
    }

    /// Parse the name of a node.
    fn node_name(&self, node: usize) -> Result<&str> {
        debug_assert!(self.token_type(node).unwrap() == TokenType::BeginNode);
        // Node name is a null-terminated string following the FDT_BEGIN_NODE token.
        self.null_terminated_string(node + FDT_TOKEN_SIZE)
    }

    /// Get the `PropertyHeader` from property at `offset`.
    fn property_header(&mut self, offset: usize) -> Result<&mut PropertyHeader> {
        debug_assert!(self.token_type(offset).unwrap() == TokenType::Property);
        Ok(PropertyHeader::from_bytes_mut(&mut self.buffer[offset + FDT_TOKEN_SIZE..]))
    }

    /// Get the null termianted string at offset `offset_dt_string` into the FDT string section.
    fn dt_string(&self, offset_dt_string: usize) -> Result<&str> {
        self.null_terminated_string(add(self.header().off_dt_strings() as usize, offset_dt_string)?)
    }

    /// Get the name from the property at `offset`.
    fn property_name(&self, offset: usize) -> Result<&str> {
        debug_assert!(self.token_type(offset).unwrap() == TokenType::Property);
        let header = PropertyHeader::from_bytes_ref(&self.buffer[offset + FDT_TOKEN_SIZE..]);
        self.dt_string(header.nameoff() as usize)
    }

    /// Get the bytes string from the property at `offset`.
    fn property_bytes(&self, offset: usize) -> Result<&[u8]> {
        debug_assert!(self.token_type(offset).unwrap() == TokenType::Property);
        let header = PropertyHeader::from_bytes_ref(&self.buffer[offset + FDT_TOKEN_SIZE..]);
        Ok(&self.buffer[offset + FDT_PROPERTY_PAYLOAD_OFFSET..][..header.len() as usize])
    }

    /// Get the offset to the next token.
    fn next_token(&self, offset: usize) -> Result<usize> {
        let skip_size = match self.token_type(offset)? {
            TokenType::Property => {
                // total skip size = token code + property header + padded property byte string
                FDT_TOKEN_SIZE
                    + size_of::<PropertyHeader>()
                    + aligned_u32_boundary(self.property_bytes(offset)?.len())?
            }
            TokenType::BeginNode => {
                // skip size = token + null terminated string with padding
                FDT_TOKEN_SIZE + aligned_u32_boundary(self.node_name(offset)?.len() + 1)?
            }
            _ => FDT_TOKEN_SIZE, // Other token types have no data.
        };
        Ok(offset + (skip_size as usize))
    }

    /// Get a mutable reference to the FDT header.
    fn header_mut(&mut self) -> &mut FdtHeader {
        FdtHeader::from_bytes_mut(self.buffer)
    }

    /// Create `len` bytes of space at position `pos` by shifting everything at/after `pos`
    /// backward.
    fn dt_struct_make_space(&mut self, pos: usize, len: usize) -> Result<()> {
        debug_assert!(pos >= self.header().off_dt_struct() as usize);
        debug_assert!(
            pos <= (self.header().off_dt_struct() + self.header().size_dt_struct()) as usize
        );
        if self.header().total_size() as usize + len > self.buffer.len() {
            return Err(FdtError::BufferTooSmall);
        }
        self.buffer.copy_within(pos..self.header().total_size() as usize, add(pos, len)?);
        self.buffer[pos..][..len].fill(0);
        let fdt_header = self.header_mut();
        fdt_header.total_size = to_u32_be(add(fdt_header.total_size() as usize, len)?)?;
        fdt_header.size_dt_struct = to_u32_be(add(fdt_header.size_dt_struct() as usize, len)?)?;
        fdt_header.off_dt_strings = to_u32_be(add(fdt_header.off_dt_strings() as usize, len)?)?;
        Ok(())
    }

    /// Shrink `len` bytes of space at position `pos` by shifting everything at/after `pos`
    /// forward. This operation is used for removing token/items.
    fn dt_struct_shrink_space(&mut self, pos: usize, len: usize) -> Result<()> {
        debug_assert!(pos >= self.header().off_dt_struct() as usize);
        debug_assert!(
            pos + len <= (self.header().off_dt_struct() + self.header().size_dt_struct()) as usize
        );
        self.buffer.copy_within(add(pos, len)?..self.header().total_size() as usize, pos);
        let fdt_header = self.header_mut();
        fdt_header.total_size = to_u32_be(sub(fdt_header.total_size() as usize, len)?)?;
        fdt_header.size_dt_struct = to_u32_be(sub(fdt_header.size_dt_struct() as usize, len)?)?;
        fdt_header.off_dt_strings = to_u32_be(sub(fdt_header.off_dt_strings() as usize, len)?)?;
        Ok(())
    }

    /// Skip the current node(and all its subnodes) and move to the token immediately following it.
    fn skip_node(&self, offset: usize) -> Result<usize> {
        // Node structure:
        // 1. FDT_BEGIN_NODE token
        // 2. Any number of FDT_NOP tokens.
        // 3. List of properties.
        // 4. List of subnodes.
        // 5. Any number of FDT_NOP tokens.
        // 6. FDT_END_NODE token.

        // Skip FDT_BEGIN_NODE
        let mut pos = self.next_token(offset)?;
        let mut nested_depth = 0;
        loop {
            match self.token_type(pos)? {
                TokenType::BeginNode => {
                    nested_depth += 1;
                }
                TokenType::EndNode => {
                    if nested_depth == 0 {
                        return self.next_token(pos);
                    }
                    nested_depth -= 1;
                }
                _ => {}
            }
            pos = self.next_token(pos)?;
        }
    }

    /// Find and get the offset of an immediate subnode. If subnode doesn't exist and `create` is
    /// true, a new subnode will be created.
    fn get_subnode(&mut self, node: usize, name: &str, create: bool) -> Result<Option<usize>> {
        debug_assert!(self.token_type(node).unwrap() == TokenType::BeginNode);
        // Skip the node's FDT_BEGIN_NODE token.
        let mut curr = self.next_token(node)?;
        // Skip FDT_NOP and properties.
        while self.token_type(curr)? == TokenType::Nop
            || self.token_type(curr)? == TokenType::Property
        {
            curr = self.next_token(curr)?;
        }
        // Search sub nodes.
        while self.token_type(curr)? == TokenType::BeginNode {
            if self.node_name(curr)? == name {
                return Ok(Some(curr));
            }
            curr = self.skip_node(curr)?;
        }

        if !create {
            return Ok(None);
        }

        // Sub node does not exists. Create an empty node:
        //
        // 1. 4 bytes FDT_BEGIN_NODE token
        // 2. null terminated name string plus padding for 4-byte alignment.
        // 3. 4 bytes FDT_END_NODE token
        let padded_name_len = aligned_u32_boundary(name.len() + 1)?;
        let new_node_len = add(FDT_TOKEN_SIZE, add(padded_name_len, FDT_TOKEN_SIZE)?)?;
        self.dt_struct_make_space(curr, new_node_len)?;
        let begin_node = curr;
        self.buffer[begin_node..add(begin_node, FDT_TOKEN_SIZE)?]
            .clone_from_slice(&FDT_BEGIN_NODE.to_be_bytes());

        let name_start = add(begin_node, FDT_TOKEN_SIZE)?;
        copy_slice(self.buffer, name_start, name.as_bytes())?;
        self.buffer[add(name_start, name.len())?] = 0;

        let end_node = add(name_start, padded_name_len)?;
        copy_slice(self.buffer, end_node, &FDT_END_NODE.to_be_bytes())?;
        Ok(Some(curr))
    }

    /// Find and return the offset of a node at `path`. If node doesn't exist and `create` is
    /// true, the node will be created.
    fn get_node(&mut self, path: &[&str], create: bool) -> Result<Option<usize>> {
        let mut curr = self.header().off_dt_struct() as usize;
        for name in path {
            if let Some(node) = self.get_subnode(curr, name, create)? {
                curr = node;
            } else {
                return Ok(None);
            }
        }
        Ok(Some(curr as usize))
    }

    /// Find and return the offset of a property from a node.
    fn get_node_property(&mut self, node: usize, prop: &str) -> Result<Option<usize>> {
        debug_assert!(self.token_type(node).unwrap() == TokenType::BeginNode);
        // Skip the node's FDT_BEGIN_NODE token.
        let mut curr = self.next_token(node)?;
        // Skip FDT_NOP token.
        while self.token_type(curr)? == TokenType::Nop {
            curr = self.next_token(curr)?;
        }
        // Scan properties.
        while self.token_type(curr)? == TokenType::Property {
            if self.property_name(curr)? == prop {
                return Ok(Some(curr));
            }
            curr = self.next_token(curr)?;
        }
        Ok(None)
    }

    /// Find and get a null terminated string from the FDT string section. Return the relative
    /// offset in the string section. If the string doesn't exist, it is added at the end.
    fn get_dt_string(&mut self, string: &str) -> Result<usize> {
        // First see if the string already exists in the string section.
        let start = self.header().off_dt_strings() as usize;
        let end = add(start, self.header().size_dt_strings() as usize)?;
        let mut pos = 0;
        while add(start, pos)? < end {
            let cand = self.dt_string(pos)?;
            if string == cand {
                return Ok(pos);
            }
            // Move to the next null-terminated string.
            pos = add(pos, add(cand.len(), 1)?)?
        }

        // Target string does not exist. Need to add it.
        let len = add(string.len(), 1)?;
        if add(self.header().total_size() as usize, len)? > self.buffer.len() {
            return Err(FdtError::BufferTooSmall);
        }
        // Update header.
        self.header_mut().total_size = to_u32_be(add(self.header().total_size() as usize, len)?)?;
        self.header_mut().size_dt_strings =
            to_u32_be(add(self.header().size_dt_strings() as usize, len)?)?;
        copy_slice(self.buffer, end, string.as_bytes())?;
        self.buffer[add(end, string.len())?] = 0;
        // Returns the relative offset.
        sub(end, self.header().off_dt_strings() as usize)
    }

    /// Set the property of a node.
    fn set_node_property(&mut self, node: usize, prop: &str, value: &[u8]) -> Result<()> {
        debug_assert!(self.token_type(node).unwrap() == TokenType::BeginNode);
        let padded_len = aligned_u32_boundary(value.len())?;
        let prop_pos = match self.get_node_property(node, prop)? {
            Some(pos) => {
                // Property exists. Resize the payload.
                let payload_pos = pos + FDT_PROPERTY_PAYLOAD_OFFSET;
                let curr_len = aligned_u32_boundary(self.property_header(pos)?.len() as usize)?;
                if curr_len > padded_len {
                    self.dt_struct_shrink_space(payload_pos, curr_len - padded_len)?;
                } else {
                    self.dt_struct_make_space(payload_pos, padded_len - curr_len)?;
                }
                self.property_header(pos)?.len = to_u32_be(value.len())?;
                pos
            }
            _ => {
                // Property does not exist. Compute offset of the end of property list for adding
                // the new property.

                // Skip FDT_BEGIN_NODE token.
                let mut pos = self.next_token(node)?;
                // Skip FDT_NOP and existing properties.
                while self.token_type(pos)? == TokenType::Nop
                    || self.token_type(pos)? == TokenType::Property
                {
                    pos = self.next_token(pos)?;
                }
                // total size = Token + Header + padded payload
                let total_prop_len = add(4, add(size_of::<PropertyHeader>(), padded_len)?)?;
                self.dt_struct_make_space(pos, total_prop_len)?;
                // Write FDT_PROP token
                copy_slice(self.buffer, pos, &FDT_PROP.to_be_bytes())?;
                // Write PropertyHeader
                let prop_header = PropertyHeader {
                    len: to_u32_be(value.len())?,
                    // Property name must be added to the FDT string section.
                    nameoff: to_u32_be(self.get_dt_string(prop)?)?,
                };
                copy_slice(self.buffer, pos + FDT_TOKEN_SIZE, prop_header.as_bytes())?;
                pos
            }
        };
        // Copy over the payload
        copy_slice(self.buffer, prop_pos + FDT_PROPERTY_PAYLOAD_OFFSET, value)?;
        Ok(())
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_new_from_slice() {
        let mut dtb_blob = include_bytes!("../test/input.dtb").to_vec();
        let mut fdt = Fdt::new(&mut dtb_blob[..]).unwrap();
        let node_path = ["dev-2", "dev-2.2", "dev-2.2.1"];
        assert_eq!(
            fdt.get_property_as_string(&node_path, "property-2").unwrap().unwrap(),
            "dev-2.2.1-property-2"
        );
    }

    #[test]
    fn test_new_from_raw_ptr() {
        let mut dtb_blob = include_bytes!("../test/input.dtb").to_vec();
        let mut scratch = vec![0u8; dtb_blob.len()];
        // SAFETY: `dtb_blob` is controlled by us and guaranteed valid.
        let mut fdt =
            unsafe { Fdt::new_init_from_raw_parts(&mut scratch[..], dtb_blob.as_ptr()).unwrap() };
        let node_path = ["dev-2", "dev-2.2", "dev-2.2.1"];
        assert_eq!(
            fdt.get_property_as_string(&node_path, "property-2").unwrap().unwrap(),
            "dev-2.2.1-property-2"
        );
    }

    #[test]
    fn test_new_from_raw_ptr_not_enough_space() {
        let mut dtb_blob = include_bytes!("../test/input.dtb").to_vec();
        let mut scratch = vec![0u8; dtb_blob.len() - 1];
        // SAFETY: `dtb_blob` is controlled by us and guaranteed valid.
        assert!(unsafe {
            Fdt::new_init_from_raw_parts(&mut scratch[..], dtb_blob.as_ptr()).is_err()
        });
    }

    #[test]
    fn test_new_no_valid_fdt() {
        let mut dtb_blob = include_bytes!("../test/input.dtb").to_vec();
        dtb_blob[..4].fill(0);
        assert!(Fdt::new(&mut dtb_blob[..]).is_err());
        let mut scratch = vec![0u8; dtb_blob.len()];
        assert!(unsafe {
            Fdt::new_init_from_raw_parts(&mut scratch[..], dtb_blob.as_ptr()).is_err()
        });
    }

    #[test]
    fn test_get_property_root_node() {
        let mut dtb_blob = include_bytes!("../test/input.dtb").to_vec();
        let mut fdt = Fdt::new(&mut dtb_blob[..]).unwrap();
        assert_eq!(fdt.get_property_as_string(&[], "info").unwrap().unwrap(), "test device tree");
    }

    #[test]
    fn test_get_property_nonexist() {
        let mut dtb_blob = include_bytes!("../test/input.dtb").to_vec();
        let mut fdt = Fdt::new(&mut dtb_blob[..]).unwrap();
        /// Node does not exist.
        assert!(fdt.get_property_as_string(&["dev-4"], "property-2").unwrap().is_none());
        /// Property does not exist.
        let node_path = ["dev-2", "dev-2.2", "dev-2.2.1"];
        assert!(fdt.get_property_as_string(&node_path, "property-4").unwrap().is_none());
    }

    /// Encode a str into a bytes array and add a null terminator.
    /// This is needed because the device tree compiler (dtc) which we use to genreate
    /// ""../test/expected_output.dtb" makes all string null-terminated.
    fn encode_str(string: &str) -> Vec<u8> {
        let mut ret = vec![0u8; string.len() + 1];
        ret[..string.len()].clone_from_slice(string.as_bytes());
        ret
    }

    #[test]
    fn test_set_property() {
        let mut dtb_blob_in = include_bytes!("../test/input.dtb").to_vec();
        let mut dtb_blob_expected = include_bytes!("../test/expected_output.dtb").to_vec();
        let mut scratch = vec![0u8; dtb_blob_expected.len()];
        // SAFETY: `dtb_blob` is controlled by us and guaranteed valid.
        let mut fdt = unsafe {
            Fdt::new_init_from_raw_parts(&mut scratch[..], dtb_blob_in.as_ptr()).unwrap()
        };

        // Set root node property
        fdt.set_property(&[], "info", &encode_str("test device tree modified")[..]).unwrap();

        // Set existing node's existing property
        let node_path = ["dev-2", "dev-2.2", "dev-2.2.1"];
        fdt.set_property(
            &node_path,
            "property-2",
            &encode_str("dev-2.2.1-property-2 modified")[..],
        )
        .unwrap();

        // Add new property to existing node.
        // A new string "property-4" will be added to the string section.
        fdt.set_property(&node_path, "property-4", &encode_str("dev-2.2.1-property-4")[..])
            .unwrap();

        // Add new node and new property.
        let node_path = ["dev-4", "dev-4.1"];
        // Property names should already exist in the string section.
        fdt.set_property(&node_path, "property-1", &encode_str("dev-4.1-property-1")[..]).unwrap();
        fdt.set_property(&node_path, "property-2", &encode_str("dev-4.1-property-2")[..]).unwrap();

        // Compare with the expected output.
        assert_eq!(scratch, dtb_blob_expected);
    }
}
