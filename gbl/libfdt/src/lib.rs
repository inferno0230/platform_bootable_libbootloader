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

//! This library provides a few wrapper APIs for libfdt_c

#![cfg_attr(not(test), no_std)]

extern crate libc;

use core::mem::size_of;
use core::slice::from_raw_parts;

use libfdt_c_def::{
    fdt_add_subnode_namelen, fdt_check_header, fdt_get_property as fdt_get_property_c, fdt_header,
    fdt_move as fdt_move_c, fdt_setprop, fdt_strerror, fdt_subnode_offset_namelen,
};

use zerocopy::Ref;

/// libfdt error type.
pub type FdtError = &'static str;
/// libfdt result type,
pub type FdtResult<T> = Result<T, FdtError>;

const OVERFLOW_ERROR: FdtError = "Integer Overflow";
const FDT_ERR_NOTFOUND: core::ffi::c_int = 1;

/// Convert libfdt_c error code to FdtResult
fn map_result(code: core::ffi::c_int) -> FdtResult<usize> {
    match code {
        // SAFETY: Static null terminated string returned from libfdt_c API.
        v if v < 0 => Err(unsafe { core::ffi::CStr::from_ptr(fdt_strerror(v)).to_str().unwrap() }),
        v => Ok(v.try_into().map_err(|_| OVERFLOW_ERROR)?),
    }
}

/// Add an immediate subnode.
fn fdt_add_subnode(fdt: &mut [u8], parent: usize, name: &str) -> FdtResult<usize> {
    // SAFETY: API from libfdt_c.
    map_result(unsafe {
        fdt_add_subnode_namelen(
            fdt.as_mut_ptr() as *mut _,
            parent.try_into().map_err(|_| OVERFLOW_ERROR)?,
            name.as_ptr() as *const _,
            name.len().try_into().map_err(|_| OVERFLOW_ERROR)?,
        )
    })
}

/// Find the offset of an immediate subnode.
fn fdt_subnode_offset(fdt: &[u8], parent: usize, name: &str) -> FdtResult<usize> {
    // SAFETY: API from libfdt_c.
    map_result(unsafe {
        fdt_subnode_offset_namelen(
            fdt.as_ptr() as *const _,
            parent.try_into().map_err(|_| OVERFLOW_ERROR)?,
            name.as_ptr() as *const _,
            name.len().try_into().map_err(|_| OVERFLOW_ERROR)?,
        )
    })
}

/// Find the offset of a node by a given node path.
fn fdt_find_node(fdt: &[u8], path: &str) -> FdtResult<usize> {
    let mut curr: usize = 0;
    for name in path.split('/') {
        if name.len() == 0 {
            continue;
        }
        curr = fdt_subnode_offset(fdt, curr, name)?;
    }
    Ok(curr)
}

/// Find the offset of a node by a given node path. Add if node does not exist.
fn fdt_find_or_add_node(fdt: &mut [u8], path: &str) -> FdtResult<usize> {
    let mut curr: usize = 0;
    for name in path.split('/') {
        if name.len() == 0 {
            continue;
        }
        curr = match fdt_subnode_offset(fdt, curr, name) {
            Ok(v) => v,
            _ => fdt_add_subnode(fdt, curr, name)?,
        };
    }
    Ok(curr)
}

/// Set property for a given node. Create the node if it doesn't exist.
pub fn fdt_set_property(fdt: &mut [u8], path: &str, name: &str, val: &[u8]) -> FdtResult<()> {
    let node = fdt_find_or_add_node(fdt, path)?;
    // SAFETY: API from libfdt_c.
    map_result(unsafe {
        fdt_setprop(
            fdt.as_mut_ptr() as *mut _,
            node.try_into().map_err(|_| OVERFLOW_ERROR)?,
            name.as_ptr() as *const _,
            val.as_ptr() as *const _,
            val.len().try_into().map_err(|_| OVERFLOW_ERROR)?,
        )
    })?;
    Ok(())
}

/// Get a property from an existing node.
pub fn fdt_get_property<'a>(fdt: &'a [u8], path: &str, name: &str) -> FdtResult<Option<&'a [u8]>> {
    let node = fdt_find_node(fdt, path)?;
    let mut len: core::ffi::c_int = 0;
    // SAFETY: API from libfdt_c.
    let ptr = unsafe {
        fdt_get_property_c(
            fdt.as_ptr() as *const _,
            node.try_into().map_err(|_| OVERFLOW_ERROR)?,
            name.as_ptr() as *const _,
            &mut len as *mut _,
        )
    };
    // SAFETY: Buffer returned by API from libfdt_c.
    match unsafe { ptr.as_ref() } {
        // SAFETY: Buffer returned by API from libfdt_c.
        Some(v) => Ok(unsafe {
            Some(from_raw_parts(
                v.data.as_ptr() as *const u8,
                len.try_into().map_err(|_| OVERFLOW_ERROR)?,
            ))
        }),
        _ => {
            if len == -FDT_ERR_NOTFOUND {
                return Ok(None);
            }
            Err(map_result(len).unwrap_err())
        }
    }
}

/// Move an FDT into a different buffer.
pub fn fdt_move(fdt: &[u8], dest: &mut [u8]) -> FdtResult<()> {
    // SAFETY: API from libfdt_c.
    map_result(unsafe {
        fdt_move_c(
            fdt.as_ptr() as *const _,
            dest.as_ptr() as *mut _,
            dest.len().try_into().map_err(|_| OVERFLOW_ERROR)?,
        )
    })?;
    Ok(())
}

/// Check and get a FDT bytes from a raw pointer.
pub unsafe fn fdt_bytes_from_ptr(fdt: *const u8) -> FdtResult<&'static [u8]> {
    map_result(fdt_check_header(fdt as *const _))?;
    let bytes = from_raw_parts(fdt, size_of::<fdt_header>());
    let totalsize =
        u32::from_be(Ref::<_, fdt_header>::new_from_prefix(bytes).unwrap().0.totalsize) as usize;
    Ok(from_raw_parts(fdt, totalsize))
}
