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

use core::ffi::CStr;
use core::mem::size_of;
use core::slice::from_raw_parts;

use libfdt_c_def::{
    fdt_add_subnode_namelen, fdt_check_header, fdt_header, fdt_setprop, fdt_strerror,
    fdt_subnode_offset_namelen,
};

use zerocopy::Ref;

/// libfdt error type.
#[derive(Debug)]
pub enum FdtError {
    CLibError(&'static str),
    InvalidInput,
    IntegerOverflow,
}

/// libfdt result type,
pub type FdtResult<T> = Result<T, FdtError>;

/// Convert libfdt_c error code to FdtResult
fn map_result(code: core::ffi::c_int) -> FdtResult<core::ffi::c_int> {
    match code {
        // SAFETY: Static null terminated string returned from libfdt_c API.
        v if v < 0 => Err(FdtError::CLibError(unsafe {
            core::ffi::CStr::from_ptr(fdt_strerror(v)).to_str().unwrap()
        })),
        v => Ok(v),
    }
}

/// Parse and get the FDT header.
fn get_fdt_header_mut(fdt: &mut [u8]) -> FdtResult<&mut fdt_header> {
    Ok(Ref::<_, fdt_header>::new_from_prefix(fdt)
        .ok_or_else(|| FdtError::InvalidInput)?
        .0
        .into_mut())
}

fn get_fdt_header_ref(fdt: &[u8]) -> FdtResult<&fdt_header> {
    Ok(Ref::<_, fdt_header>::new_from_prefix(fdt)
        .ok_or_else(|| FdtError::InvalidInput)?
        .0
        .into_ref())
}

/// Check that total size in FDT header is does not exceed buffer size.
fn fdt_check_totalsize(fdt: &[u8]) -> FdtResult<()> {
    match (u32::from_be(get_fdt_header_ref(fdt)?.totalsize) as usize) <= fdt.len() {
        true => Ok(()),
        _ => Err(FdtError::InvalidInput),
    }
}

/// Add an immediate subnode.
fn fdt_add_subnode(
    fdt: &mut [u8],
    parent: core::ffi::c_int,
    name: &str,
) -> FdtResult<core::ffi::c_int> {
    // SAFETY: API from libfdt_c.
    map_result(unsafe {
        fdt_add_subnode_namelen(
            fdt.as_mut_ptr() as *mut _,
            parent,
            name.as_ptr() as *const _,
            name.len().try_into().map_err(|_| FdtError::IntegerOverflow)?,
        )
    })
}

/// Find the offset of an immediate subnode.
fn fdt_subnode_offset(
    fdt: &[u8],
    parent: core::ffi::c_int,
    name: &str,
) -> FdtResult<core::ffi::c_int> {
    // SAFETY: API from libfdt_c.
    map_result(unsafe {
        fdt_subnode_offset_namelen(
            fdt.as_ptr() as *const _,
            parent,
            name.as_ptr() as *const _,
            name.len().try_into().map_err(|_| FdtError::IntegerOverflow)?,
        )
    })
}

/// Find the offset of a node by a given node path.
fn fdt_find_node(fdt: &[u8], path: &str) -> FdtResult<core::ffi::c_int> {
    let mut curr: core::ffi::c_int = 0;
    for name in path.split('/') {
        if name.len() == 0 {
            continue;
        }
        curr = fdt_subnode_offset(fdt, curr, name)?;
    }
    Ok(curr)
}

/// Find the offset of a node by a given node path. Add if node does not exist.
fn fdt_find_or_add_node(fdt: &mut [u8], path: &str) -> FdtResult<core::ffi::c_int> {
    let mut curr: core::ffi::c_int = 0;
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
pub fn fdt_set_property(fdt: &mut [u8], path: &str, name: &CStr, val: &[u8]) -> FdtResult<()> {
    fdt_check_totalsize(fdt)?;
    let node = fdt_find_or_add_node(fdt, path)?;
    // SAFETY: API from libfdt_c.
    map_result(unsafe {
        fdt_setprop(
            fdt.as_mut_ptr() as *mut _,
            node,
            name.to_bytes_with_nul().as_ptr() as *const _,
            val.as_ptr() as *const _,
            val.len().try_into().map_err(|_| FdtError::IntegerOverflow)?,
        )
    })?;
    Ok(())
}

/// Get a property from an existing node.
pub fn fdt_get_property<'a>(fdt: &'a [u8], path: &str, name: &CStr) -> FdtResult<&'a [u8]> {
    fdt_check_totalsize(fdt)?;
    // SAFETY: API from libfdt_c.
    let node = fdt_find_node(fdt, path)?;
    let mut len: core::ffi::c_int = 0;
    // SAFETY: API from libfdt_c.
    let ptr = unsafe {
        libfdt_c_def::fdt_get_property(
            fdt.as_ptr() as *const _,
            node,
            name.to_bytes_with_nul().as_ptr() as *const _,
            &mut len as *mut _,
        )
    };
    // SAFETY: Buffer returned by API from libfdt_c.
    match unsafe { ptr.as_ref() } {
        // SAFETY: Buffer returned by API from libfdt_c.
        Some(v) => Ok(unsafe {
            from_raw_parts(
                v.data.as_ptr() as *const u8,
                len.try_into().map_err(|_| FdtError::IntegerOverflow)?,
            )
        }),
        _ => Err(map_result(len).unwrap_err()),
    }
}

/// Move an FDT into a different buffer and update totalsize at the destination.
pub fn fdt_move_and_resize(fdt: &[u8], dest: &mut [u8]) -> FdtResult<()> {
    fdt_check_totalsize(fdt)?;
    // SAFETY: API from libfdt_c.
    map_result(unsafe {
        libfdt_c_def::fdt_move(
            fdt.as_ptr() as *const _,
            dest.as_ptr() as *mut _,
            dest.len().try_into().map_err(|_| FdtError::IntegerOverflow)?,
        )
    })?;
    let new_size: u32 = dest.len().try_into().map_err(|_| FdtError::IntegerOverflow)?;
    get_fdt_header_mut(dest)?.totalsize = new_size.to_be();
    Ok(())
}

/// Check and get a FDT bytes from a raw pointer.
/// Caller should guaranteed that:
///   1. fdt must point to a single allocated block of memory
///   2. the memory at fdt must remain valid and unmodified while the returned slice exists.
pub unsafe fn fdt_bytes_from_ptr(fdt: *const u8) -> FdtResult<&'static [u8]> {
    map_result(fdt_check_header(fdt as *const _))?;
    let bytes = from_raw_parts(fdt, size_of::<fdt_header>());
    Ok(from_raw_parts(fdt, u32::from_be(get_fdt_header_ref(bytes)?.totalsize) as usize))
}

#[cfg(test)]
mod test {
    use super::*;

    fn to_cstr(s: &str) -> &CStr {
        CStr::from_bytes_with_nul(s.as_bytes()).unwrap()
    }

    #[test]
    fn test_get_property() {
        let dtb = include_bytes!("../test/test.dtb").to_vec();
        assert_eq!(
            CStr::from_bytes_with_nul(fdt_get_property(&dtb[..], "/", to_cstr("info\0")).unwrap())
                .unwrap()
                .to_str()
                .unwrap(),
            "test device tree"
        );
        assert_eq!(
            CStr::from_bytes_with_nul(
                fdt_get_property(&dtb[..], "/dev-2/dev-2.2/dev-2.2.1", to_cstr("property-1\0"))
                    .unwrap()
            )
            .unwrap()
            .to_str()
            .unwrap(),
            "dev-2.2.1-property-1"
        );
    }

    #[test]
    fn test_get_property_bad_fdt() {
        let mut dtb = include_bytes!("../test/test.dtb").to_vec();
        dtb[..4].fill(0);
        assert!(fdt_get_property(&dtb[..], "/", to_cstr("info\0")).is_err());
    }

    #[test]
    fn test_set_property() {
        let dtb_in = include_bytes!("../test/test.dtb").to_vec();
        let mut dtb = vec![0u8; dtb_in.len() + 1024];
        fdt_move_and_resize(&dtb_in[..], &mut dtb[..]).unwrap();
        assert_eq!(
            u32::from_be(get_fdt_header_ref(&dtb[..]).unwrap().totalsize) as usize,
            dtb.len()
        );
        let data = vec![0x11u8, 0x22u8, 0x33u8];
        fdt_set_property(&mut dtb[..], "/new-node", to_cstr("custom\0"), &data).unwrap();
        assert_eq!(
            fdt_get_property(&dtb[..], "/new-node", to_cstr("custom\0")).unwrap().to_vec(),
            data
        );
    }

    #[test]
    fn test_invalid_fdt_totalsize() {
        let dtb_in = include_bytes!("../test/test.dtb").to_vec();
        let mut dtb = vec![0u8; dtb_in.len() + 1024];
        let dtb_in_invalid = &dtb_in[..dtb_in.len() - 1];

        assert!(fdt_move_and_resize(&dtb_in_invalid[..], &mut dtb[..]).is_err());

        assert!(fdt_get_property(&dtb_in_invalid[..], "/", to_cstr("info\0")).is_err());

        fdt_move_and_resize(&dtb_in[..], &mut dtb[..]).unwrap();
        let data = vec![0x11u8, 0x22u8, 0x33u8];
        let shortened = dtb.len() - 1;
        let dtb_invalid = &mut dtb[..shortened];
        assert!(fdt_set_property(&mut dtb_invalid[..], "/new-node", to_cstr("custom\0"), &data)
            .is_err());
    }

    #[test]
    fn test_fdt_bytes_from_ptr() {
        let dtb_in = include_bytes!("../test/test.dtb").to_vec();
        // SAFETY: Pointer points to `dtb_in`.
        let dtb = unsafe { fdt_bytes_from_ptr(dtb_in.as_ptr()).unwrap() };
        assert_eq!(dtb.len(), dtb_in.len());
        assert_eq!(
            CStr::from_bytes_with_nul(fdt_get_property(&dtb[..], "/", to_cstr("info\0")).unwrap())
                .unwrap()
                .to_str()
                .unwrap(),
            "test device tree"
        );
        assert_eq!(
            CStr::from_bytes_with_nul(
                fdt_get_property(&dtb[..], "/dev-2/dev-2.2/dev-2.2.1", to_cstr("property-1\0"))
                    .unwrap()
            )
            .unwrap()
            .to_str()
            .unwrap(),
            "dev-2.2.1-property-1"
        );
    }
}
