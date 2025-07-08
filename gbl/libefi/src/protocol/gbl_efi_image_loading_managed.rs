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

//! The module implement APIs that managed safe access to global reserved memory.

use crate::{
    efi_call,
    protocol::{Protocol, ProtocolInfo},
};
use alloc::{vec, vec::Vec};
use arrayvec::ArrayString;
use core::{
    ops::{Deref, DerefMut},
    slice::from_raw_parts_mut,
};
use efi_types::{
    EfiGuid, GblEfiImageBuffer, GblEfiImageInfo, GblEfiImageLoadingProtocol, PARTITION_NAME_LEN_U16,
};
use liberror::{Error, Result};
use spin::{Mutex, MutexGuard};

pub(crate) struct GblImageLoadingProtocol;

impl ProtocolInfo for GblImageLoadingProtocol {
    type InterfaceType = GblEfiImageLoadingProtocol;

    const GUID: EfiGuid =
        EfiGuid::new(0xdb84b4fa, 0x53bd, 0x4436, [0x98, 0xa7, 0x4e, 0x02, 0x71, 0x42, 0x8b, 0xa8]);
}

// Protocol interface wrappers.
impl Protocol<'_, GblImageLoadingProtocol> {
    /// Wrapper of `GBL_IMAGE_LOADING_PROTOCOL.get_buffer()`.
    ///
    /// The API queries platform reserved memory range associated with the given `name`.
    ///
    /// Returns the a tuple (<address>, <size>) corresponding to the memory address and size.
    pub fn get_buffer(&self, name: &str, size_hint: usize) -> Result<(usize, usize)> {
        let mut info = GblEfiImageInfo { SizeBytes: size_hint, ..Default::default() };
        let encoded = name.encode_utf16();
        if encoded.clone().count() > info.ImageType.len() {
            return Err(Error::BufferTooSmall(Some(encoded.clone().count())));
        }
        info.ImageType.iter_mut().zip(encoded).for_each(|(dst, src)| *dst = src);
        let mut out: GblEfiImageBuffer = Default::default();
        // SAFETY:
        // `self.interface()?` guarantees self.interface is non-null and points to a valid object
        // established by `Protocol::new()`.
        // `self.interface`, `info` and `gbl_buffer` are input/output parameters. They outlive the
        // call and will not be retained.
        unsafe { efi_call!(self.interface()?.get_buffer, self.interface, &mut info, &mut out)? };
        Ok((out.Memory as _, out.SizeBytes))
    }
}

/// Initializes and accesses all installed GblImageLoadingProtocol on this platform exclusively.
#[cfg(not(test))]
pub(crate) fn with_protocols<T>(
    init: bool,
    f: impl FnOnce(&mut dyn Iterator<Item = Protocol<'static, GblImageLoadingProtocol>>) -> Result<T>,
) -> Result<T> {
    let (Some(entry), _) = crate::allocation::internal_efi_entry_and_rt() else {
        return Err(Error::InvalidState);
    };

    // Stores the raw handle of all installed GblImageLoadingProtocol protocols.
    static HANDLES: Mutex<Vec<usize>> = Mutex::new(vec![]);

    // We don't expect this function to be called in multiple concurrent processes. Therefore
    // locking should always succeed.
    let mut handles = HANDLES.try_lock().unwrap();

    // Initializes if handles is empty and `init` is true.
    if handles.is_empty() && init {
        let bs = entry.system_table().boot_services();
        let prot_handles = bs.locate_handle_buffer_by_protocol::<GblImageLoadingProtocol>()?;
        for v in prot_handles.handles() {
            // Opens and holds the protocol exclusively, so that we are the only one that can get
            // reserved memory.
            let h = bs
                .open_protocol_with_flags::<GblImageLoadingProtocol>(
                    *v,
                    efi_types::EFI_OPEN_PROTOCOL_ATTRIBUTE_EXCLUSIVE,
                )
                .inspect_err(|e| {
                    crate::efi_println!(entry, "Faile to open image loading protocol: {e}\r\n")
                })?
                .interface as _;
            handles.push(h);
        }
    }

    if !handles.is_empty() {
        // SAFETY:
        // * `HANDLES` stores valid pointers to `GblEfiImageLoadingProtocol` structure because they
        //   are take from the matching protocols open with
        //   `open_protocol_with_flags::<GblImageLoadingProtocol>`.
        // * The protocol can only live until ExitBootService and thus have the same lifetime as
        //   `entry`.
        return f(&mut handles.iter().map(|v| unsafe {
            Protocol::<GblImageLoadingProtocol>::new(
                crate::DeviceHandle(core::ptr::null_mut()),
                *v as _,
                entry,
            )
        }));
    }

    return Err(Error::NotFound);
}

/// Placeholder for test build.
#[cfg(test)]
pub(crate) fn with_protocols<T>(
    _: bool,
    _: impl FnOnce(&mut dyn Iterator<Item = Protocol<'static, GblImageLoadingProtocol>>) -> Result<T>,
) -> Result<T> {
    unreachable!()
}

// Global buffer pool for traking buffers obtained from `GblImageLoadingProtocol`.
static BUFFER_POOL: BufferPool<128> = BufferPool::new();

/// Buffer type returned by `gbl_get_reserved_mem()`
pub type GblReservedMem = BufferGuard<'static, 'static>;

/// Gets reserved memory associated with the given `name` from UEFI firmware via
/// `GblImageLoadingProtocol`.
///
/// If not found and `default` is non-zero, allocates a buffer of size `default` from heap.
pub fn gbl_get_reserved_mem(name: &str, size: usize, default: usize) -> Result<GblReservedMem> {
    // Checks if the memory is already registered in the pool.
    match BUFFER_POOL.get(name, false) {
        Err(Error::NotFound) => {}
        v => return v,
    };

    // Searches all protocols to find the reserve memory range associated with `name`
    let (addr, sz) = match with_protocols(false, |protocols| {
        protocols
            .map(|v| v.get_buffer(name, size))
            .find(|v| !matches!(v, Err(Error::NotFound)))
            .unwrap_or(Err(Error::NotFound))
    }) {
        Err(Error::NotFound) if default > 0 => Ok((0, default)),
        v => v,
    }?;

    // Creates a new entry.
    let mut add = BUFFER_POOL.get(name, true)?;
    match (addr, sz) {
        (0, sz) => {
            #[cfg(not(test))]
            crate::efi_try_print!("Allocated {sz:#x} bytes for memory \"{name}\"\r\n");
            *add.0 = Buffer::Allocated(vec![0u8; sz])
        }
        (addr, sz) => {
            #[cfg(not(test))]
            crate::efi_try_print!("Found reserved memory \"{name}\" @{addr:#x}, sz: {sz:#x}\r\n");
            // SAFETY:
            // * The protocol specification requires that all reserved memories returned from
            //   this protocol are associated with a unique name, remains valid for read/write and
            //   exclusively accessed by GBL for its lifetime.
            // * `name` is guaranteed unique as established by `BUFFER_POOL.get(name, true)?`.
            //   Therefore, the created slice is guaranteed to be a unique borrow of the memory in
            //   the program.
            *add.0 = Buffer::Borrowed(unsafe { from_raw_parts_mut(addr as _, sz) })
        }
    };
    Ok(add)
}

/// Removes a buffer from the global pool.
pub fn gbl_release_reserved_mem(name: &str) -> Result<()> {
    match BUFFER_POOL.clear(name)? {
        Buffer::Borrowed(_v) => {
            #[cfg(not(test))]
            crate::efi_try_print!(
                "Released reserved memory \"{name}\" @{:?}, sz: {:#x}\r\n",
                _v.as_ptr(),
                _v.len()
            );
        }
        Buffer::Allocated(_v) => {
            #[cfg(not(test))]
            crate::efi_try_print!("Released allocated memory \"{name}\" sz: {:#x}\r\n", _v.len());
        }
    }
    Ok(())
}

/// Represents a borrowed or heap allocated buffer.
#[derive(Debug)]
enum Buffer<'a> {
    /// A borrowed buffer.
    Borrowed(&'a mut [u8]),
    /// An hape allcoated buffer.
    Allocated(Vec<u8>),
}

impl Default for Buffer<'_> {
    fn default() -> Self {
        Self::Borrowed(&mut [])
    }
}

/// Buffer type returned by BufferPool.get().
pub struct BufferGuard<'a, 'b>(MutexGuard<'a, Buffer<'b>>);

impl Deref for BufferGuard<'_, '_> {
    type Target = [u8];

    fn deref(&self) -> &Self::Target {
        match self.0.deref() {
            Buffer::Borrowed(v) => &v[..],
            Buffer::Allocated(v) => &v[..],
        }
    }
}

impl DerefMut for BufferGuard<'_, '_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        match self.0.deref_mut() {
            Buffer::Borrowed(v) => &mut v[..],
            Buffer::Allocated(v) => &mut v[..],
        }
    }
}

/// A simple buffer pool that supports interiror muatbility.
struct BufferPool<'a, const N: usize> {
    // Stores the names associated with the buffers.
    // It needs to be independently accessible to support querying existence even when the
    // corresponding buffer may be locked.
    names: Mutex<[Option<ArrayString<{ (PARTITION_NAME_LEN_U16 * 2) as usize }>>; N]>,
    // Stores the buffer. Each buffer need be independently accessible as caller may acquire
    // multiples of them.
    buffers: [Mutex<Buffer<'a>>; N],
}

impl<'a, const N: usize> BufferPool<'a, N> {
    /// Creates a new instance
    const fn new() -> Self {
        Self {
            names: Mutex::new([const { None }; N]),
            buffers: [const { Mutex::new(Buffer::Borrowed(&mut [])) }; N],
        }
    }

    /// Finds buffer associated with the given `name`, or creates a new entry if not found when `add`
    /// is true.
    fn get(&self, name: &str, add: bool) -> Result<BufferGuard<'_, 'a>> {
        let name = ArrayString::from(name).map_err(|_| Error::InvalidInput)?;
        let mut names = self.names.try_lock().ok_or(Error::NotReady)?;
        match names.iter().position(|v| v.as_ref() == Some(&name)) {
            Some(idx) => Ok(BufferGuard(self.buffers[idx].try_lock().ok_or(Error::NotReady)?)),
            None if add => {
                let idx = names.iter().position(|v| v.is_none()).ok_or(Error::OutOfResources)?;
                names[idx] = Some(name);
                Ok(BufferGuard(self.buffers[idx].try_lock().unwrap())) // Should not be in use.
            }
            _ => Err(Error::NotFound),
        }
    }

    /// Removes an existing buffer.
    fn clear(&self, name: &str) -> Result<Buffer<'_>> {
        let name = ArrayString::from(name).map_err(|_| Error::InvalidInput)?;
        let mut names = self.names.try_lock().ok_or(Error::NotReady)?;
        let idx = names.iter().position(|v| v.as_ref() == Some(&name)).ok_or(Error::NotFound)?;
        let res = core::mem::take(self.buffers[idx].try_lock().ok_or(Error::NotReady)?.deref_mut());
        names[idx] = None;
        Ok(res)
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_get() {
        let mut buf = (0..16).collect::<Vec<_>>();
        let pool = BufferPool::<2>::new();

        // Add allocated buffer.
        assert!(matches!(pool.get("alloc", false), Err(Error::NotFound)));
        *pool.get("alloc", true).unwrap().0 = Buffer::Allocated(vec![0u8; 16]);
        assert_eq!(&mut pool.get("alloc", false).unwrap()[..], [0; 16]);

        // Add borrowed buffer
        assert!(matches!(pool.get("borrow", false), Err(Error::NotFound)));
        *pool.get("borrow", true).unwrap().0 = Buffer::Borrowed(&mut buf[..]);
        assert_eq!(&mut pool.get("borrow", false).unwrap()[..], (0..16).collect::<Vec<_>>());
        pool.get("borrow", true).unwrap().fill(1);

        drop(pool);
        assert_eq!(buf, [1; 16]);
    }

    #[test]
    fn test_clear() {
        let pool = BufferPool::<2>::new();
        *pool.get("alloc", true).unwrap().0 = Buffer::Allocated(vec![0u8; 16]);
        assert_eq!(&mut pool.get("alloc", false).unwrap()[..], [0; 16]);
        pool.clear("alloc").unwrap();
        assert!(matches!(pool.get("alloc", false), Err(Error::NotFound)));
    }

    #[test]
    fn test_get_busy() {
        let pool = BufferPool::<2>::new();
        let _a = pool.get("buf", true).unwrap();
        assert!(matches!(pool.get("buf", false), Err(Error::NotReady)));
        assert!(matches!(pool.get("buf", true), Err(Error::NotReady)));
        assert!(matches!(pool.clear("buf"), Err(Error::NotReady)));
    }

    #[test]
    fn test_get_out_of_resource() {
        let pool = BufferPool::<1>::new();
        pool.get("buf1", true).unwrap();
        assert!(matches!(pool.get("buf2", true), Err(Error::OutOfResources)));
    }
}
