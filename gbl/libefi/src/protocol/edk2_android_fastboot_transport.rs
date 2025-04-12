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

//! Rust wrapper for `GBL_EFI_FASTBOOT_USB_PROTOCOL`.

use crate::{
    efi_call,
    protocol::{Protocol, ProtocolInfo},
    Event, EventNotify, EventType, Tpl,
};
use alloc::boxed::Box;
use core::{
    ffi::c_void,
    ptr::null_mut,
    slice::from_raw_parts,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};
use efi_types::{EfiEdk2AndroidFastbootTransportProtocol, EfiGuid};
use liberror::{Error, Result};

/// GBL_EFI_FASTBOOT_USB_PROTOCOL
pub struct Edk2AndroidFastbootTransportProtocol;

impl ProtocolInfo for Edk2AndroidFastbootTransportProtocol {
    type InterfaceType = EfiEdk2AndroidFastbootTransportProtocol;

    const GUID: EfiGuid =
        EfiGuid::new(0x74bd9fe0, 0x8902, 0x11e3, [0xb9, 0xd3, 0xf7, 0x22, 0x38, 0xfc, 0x9a, 0x31]);
}

// Protocol interface wrappers.
impl Protocol<'_, Edk2AndroidFastbootTransportProtocol> {
    /// Wrapper of `EfiEdk2AndroidFastbootTransportProtocol.Start()`
    pub fn start(&self, recevie_event: &Event) -> Result<()> {
        // SAFETY:
        // `self.interface()?` guarantees self.interface is non-null and points to a valid object
        // established by `Protocol::new()`.
        unsafe { efi_call!(self.interface()?.start, recevie_event.efi_event) }
    }

    /// Wrapper of `EfiEdk2AndroidFastbootTransportProtocol.Stop()`
    pub fn stop(&self) -> Result<()> {
        // SAFETY:
        // `self.interface()?` guarantees self.interface is non-null and points to a valid object
        // established by `Protocol::new()`.
        unsafe { efi_call!(self.interface()?.stop,) }
    }

    /// Wrapper of `EfiEdk2AndroidFastbootTransportProtocol.Receive()`
    pub fn receive(&self, out: &mut [u8]) -> Result<usize> {
        let mut size = 0usize;
        let mut buffer: *mut c_void = null_mut();
        // SAFETY:
        // * `self.interface()?` guarantees self.interface is non-null and points to a valid object
        //   established by `Protocol::new()`.
        // * `size` and `buffer` are for input/output only. They outlive the call and will not be
        //   retained.
        match unsafe { efi_call!(self.interface()?.receive, &mut size, &mut buffer) } {
            Err(Error::NotReady) => return Ok(0),
            _ => {}
        }

        // SAFETY:
        // * By the UEFI definition of this interface, on success, `buffer` points to a valid buffer with length `size`. It remains valid until caller frees it with BootServices.FreePool().
        let data = unsafe { from_raw_parts(buffer as _, size) };
        let res = out
            .get_mut(..size)
            .ok_or(Error::BufferTooSmall(Some(size)))
            .and_then(|v| Ok(v.clone_from_slice(data)));
        // Frees the buffer.
        self.efi_entry().system_table().boot_services().free_pool(buffer).unwrap();
        Ok(res.map(|_| size)?)
    }

    /// Wrapper of `EfiEdk2AndroidFastbootTransportProtocol.Send()`
    pub fn send(&self, data: &[u8]) -> Result<()> {
        // Stores the address of a globally static EfiEvent passed to the UEFI firmware for
        // notifying fatal errors.
        static FATAL_ERROR_EVENT_ADDR: AtomicUsize = AtomicUsize::new(0);
        static FATAL_ERROR_OCURRED: AtomicBool = AtomicBool::new(false);
        let mut event_addr = FATAL_ERROR_EVENT_ADDR.load(Ordering::Relaxed);
        if event_addr == 0 {
            let cb = Box::leak(Box::new(|_| FATAL_ERROR_OCURRED.store(true, Ordering::Relaxed)));
            let notify = Box::leak(Box::new(EventNotify::new(Tpl::Callback, cb)));
            // SAFETY: the notification callback in `cb` never allocates, deallocates, or panics. It
            // only performs thread-safe operations.
            let event = unsafe {
                self.efi_entry()
                    .system_table()
                    .boot_services()
                    .create_event_with_notification(EventType::TimerNotifySignal, notify)?
            };
            event_addr = &mut Box::leak(Box::new(event)).efi_event as *mut _ as _;
            FATAL_ERROR_EVENT_ADDR.swap(event_addr, Ordering::Relaxed);
        }

        if FATAL_ERROR_OCURRED.load(Ordering::Relaxed) {
            return Err(Error::DeviceError);
        }

        // SAFETY:
        // * `self.interface()?` guarantees self.interface is non-null and points to a valid object
        //   established by `Protocol::new()`.
        // * `data.as_ptr()` is for input only. It outlives the call and will not be retained. In
        //   particular, the protocol requires that the data is either sent or copied and queued
        //   into internal TX buffers.
        // * `event_addr` points to a valid EfiEvent and is valid for static lifetime. The event is
        //   only used by UEFI firmware and not by GBL after creation.
        unsafe {
            efi_call!(self.interface()?.send, data.len(), data.as_ptr() as _, event_addr as _)?
        };
        Ok(())
    }
}
