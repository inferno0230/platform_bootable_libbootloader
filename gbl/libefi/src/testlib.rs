// Copyright (C) 2024  Google LLC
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

use core::ptr::null_mut;
use efi::defs::{
    EfiBootService, EfiEvent, EfiEventNotify, EfiGuid, EfiHandle, EfiLocateHandleSearchType,
    EfiMemoryDescriptor, EfiStatus, EfiSystemTable, EfiTpl,
    EFI_LOCATE_HANDLE_SEARCH_TYPE_BY_PROTOCOL, EFI_OPEN_PROTOCOL_ATTRIBUTE_BY_HANDLE_PROTOCOL,
    EFI_STATUS_SUCCESS,
};
use efi::DeviceHandle;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::mem::size_of;

/// A structure to store the traces of arguments/outputs for EFI methods.
#[derive(Default)]
pub struct EfiCallTraces {
    pub free_pool_trace: FreePoolTrace,
    pub open_protocol_trace: OpenProtocolTrace,
    pub close_protocol_trace: CloseProtocolTrace,
    pub locate_handle_buffer_trace: LocateHandleBufferTrace,
    pub get_memory_map_trace: GetMemoryMapTrace,
    pub exit_boot_services_trace: ExitBootServicespTrace,
    pub create_event_trace: CreateEventTrace,
    pub close_event_trace: CloseEventTrace,
    pub check_event_trace: CheckEventTrace,
}

// Declares a global instance of EfiCallTraces.
// Need to use thread local storage because rust unit test is multi-threaded.
thread_local! {
    static EFI_CALL_TRACES: RefCell<EfiCallTraces> = RefCell::new(Default::default());
}

/// Exports for unit-test in submodules.
pub fn efi_call_traces() -> &'static std::thread::LocalKey<RefCell<EfiCallTraces>> {
    &EFI_CALL_TRACES
}

/// EFI_BOOT_SERVICE.FreePool() test implementation.
#[derive(Default)]
pub struct FreePoolTrace {
    // Capture `buf`
    pub inputs: VecDeque<*mut core::ffi::c_void>,
}

/// Mock of the `EFI_BOOT_SERVICE.FreePool` C API in test environment.
extern "C" fn free_pool(buf: *mut core::ffi::c_void) -> EfiStatus {
    EFI_CALL_TRACES.with(|traces| {
        traces.borrow_mut().free_pool_trace.inputs.push_back(buf);
        EFI_STATUS_SUCCESS
    })
}

/// EFI_BOOT_SERVICE.OpenProtocol() test implementation.
#[derive(Default)]
pub struct OpenProtocolTrace {
    // Capture `handle`, `protocol_guid`, `agent_handle`.
    pub inputs: VecDeque<(DeviceHandle, EfiGuid, EfiHandle)>,
    // Return `intf`, EfiStatus.
    pub outputs: VecDeque<(EfiHandle, EfiStatus)>,
}

/// Mock of the `EFI_BOOT_SERVICE.OpenProtocol` C API in test environment.
///
/// # Safety
///
///   Caller should guarantee that `intf` and `protocol_guid` point to valid memory locations.
unsafe extern "C" fn open_protocol(
    handle: EfiHandle,
    protocol_guid: *const EfiGuid,
    intf: *mut *mut core::ffi::c_void,
    agent_handle: EfiHandle,
    _: EfiHandle,
    attr: u32,
) -> EfiStatus {
    assert_eq!(attr, EFI_OPEN_PROTOCOL_ATTRIBUTE_BY_HANDLE_PROTOCOL);
    EFI_CALL_TRACES.with(|traces| {
        let trace = &mut traces.borrow_mut().open_protocol_trace;
        trace.inputs.push_back((DeviceHandle::new(handle), *protocol_guid, agent_handle));

        let (intf_handle, status) = trace.outputs.pop_front().unwrap();
        *intf = intf_handle;

        status
    })
}

/// EFI_BOOT_SERVICE.CloseProtocol() test implementation.
#[derive(Default)]
pub struct CloseProtocolTrace {
    // Capture `handle`, `protocol_guid`, `agent_handle`
    pub inputs: VecDeque<(DeviceHandle, EfiGuid, EfiHandle)>,
}

/// Mock of the `EFI_BOOT_SERVICE.CloseProtocol` C API in test environment.
///
/// # Safety
///
///   Caller should guarantee that `protocol_guid` points to valid memory location.
unsafe extern "C" fn close_protocol(
    handle: EfiHandle,
    protocol_guid: *const EfiGuid,
    agent_handle: EfiHandle,
    _: EfiHandle,
) -> EfiStatus {
    EFI_CALL_TRACES.with(|traces| {
        traces.borrow_mut().close_protocol_trace.inputs.push_back((
            DeviceHandle::new(handle),
            *protocol_guid,
            agent_handle,
        ));
        EFI_STATUS_SUCCESS
    })
}

/// EFI_BOOT_SERVICE.LocateHandleBuffer.
#[derive(Default)]
pub struct LocateHandleBufferTrace {
    // Capture `protocol`.
    pub inputs: VecDeque<EfiGuid>,
    // For returning in `num_handles` and `buf`.
    pub outputs: VecDeque<(usize, *mut DeviceHandle)>,
}

/// Mock of the `EFI_BOOT_SERVICE.LocateHandleBuffer` C API in test environment.
///
/// # Safety
///
///   Caller should guarantee that `num_handles` and `buf` point to valid memory locations.
unsafe extern "C" fn locate_handle_buffer(
    search_type: EfiLocateHandleSearchType,
    protocol: *const EfiGuid,
    search_key: *mut core::ffi::c_void,
    num_handles: *mut usize,
    buf: *mut *mut EfiHandle,
) -> EfiStatus {
    assert_eq!(search_type, EFI_LOCATE_HANDLE_SEARCH_TYPE_BY_PROTOCOL);
    assert_eq!(search_key, null_mut());
    EFI_CALL_TRACES.with(|traces| {
        let trace = &mut traces.borrow_mut().locate_handle_buffer_trace;
        trace.inputs.push_back(*protocol);

        let (num, handles) = trace.outputs.pop_front().unwrap();
        *num_handles = num as usize;
        *buf = handles as *mut EfiHandle;

        EFI_STATUS_SUCCESS
    })
}

/// EFI_BOOT_SERVICE.GetMemoryMap.
#[derive(Default)]
pub struct GetMemoryMapTrace {
    // Capture `memory_map_size` and `memory_map` argument.
    pub inputs: VecDeque<(usize, *mut EfiMemoryDescriptor)>,
    // Output value `map_key`, `memory_map_size`.
    pub outputs: VecDeque<(usize, usize)>,
}

/// Mock of the `EFI_BOOT_SERVICE.GetMemoryMap` C API in test environment.
///
/// # Safety
///
///   Caller should guarantee that `memory_map_size`, `map_key` and `desc_size` point to valid
///   memory locations.
unsafe extern "C" fn get_memory_map(
    memory_map_size: *mut usize,
    memory_map: *mut EfiMemoryDescriptor,
    map_key: *mut usize,
    desc_size: *mut usize,
    _: *mut u32,
) -> EfiStatus {
    EFI_CALL_TRACES.with(|traces| {
        let trace = &mut traces.borrow_mut().get_memory_map_trace;
        trace.inputs.push_back((unsafe { *memory_map_size }, memory_map));
        (*map_key, *memory_map_size) = trace.outputs.pop_front().unwrap();
        *desc_size = size_of::<EfiMemoryDescriptor>();
        EFI_STATUS_SUCCESS
    })
}

/// EFI_BOOT_SERVICE.ExitBootServices.
#[derive(Default)]
pub struct ExitBootServicespTrace {
    // Capture `image_handle`, `map_key`
    pub inputs: VecDeque<(EfiHandle, usize)>,
}

/// Mock of the `EFI_BOOT_SERVICE.ExitBootServices` C API in test environment.
extern "C" fn exit_boot_services(image_handle: EfiHandle, map_key: usize) -> EfiStatus {
    EFI_CALL_TRACES.with(|traces| {
        let trace = &mut traces.borrow_mut().exit_boot_services_trace;
        trace.inputs.push_back((image_handle, map_key));
        EFI_STATUS_SUCCESS
    })
}

/// EFI_BOOT_SERVICE.CreateEvent.
#[derive(Default)]
pub struct CreateEventTrace {
    // Capture `type_`, `notify_tpl`, `notify_fn`, `notify_ctx`
    pub inputs: VecDeque<(u32, EfiTpl, EfiEventNotify, *mut core::ffi::c_void)>,
    // Output a EfiEvent.
    pub outputs: VecDeque<EfiEvent>,
}

/// Mock of the `EFI_BOOT_SERVICE.CreateEvent` C API in test environment.
///
/// # Safety
///
///   Caller should guarantee that `event` points to valid memory location.
unsafe extern "C" fn create_event(
    type_: u32,
    notify_tpl: EfiTpl,
    notify_fn: EfiEventNotify,
    notify_ctx: *mut core::ffi::c_void,
    event: *mut EfiEvent,
) -> EfiStatus {
    EFI_CALL_TRACES.with(|traces| {
        let trace = &mut traces.borrow_mut().create_event_trace;
        trace.inputs.push_back((type_, notify_tpl, notify_fn, notify_ctx));
        *event = trace.outputs.pop_front().unwrap();
        EFI_STATUS_SUCCESS
    })
}

/// EFI_BOOT_SERVICE.CloseEvent.
#[derive(Default)]
pub struct CloseEventTrace {
    // Capture `event`
    pub inputs: VecDeque<EfiEvent>,
}

/// Mock of the `EFI_BOOT_SERVICE.CloseEvent` C API in test environment.
extern "C" fn close_event(event: EfiEvent) -> EfiStatus {
    EFI_CALL_TRACES.with(|traces| {
        let trace = &mut traces.borrow_mut().close_event_trace;
        trace.inputs.push_back(event);
        EFI_STATUS_SUCCESS
    })
}

/// EFI_BOOT_SERVICE.CheckEvent.
#[derive(Default)]
pub struct CheckEventTrace {
    // EfiStatus for return.
    pub outputs: VecDeque<EfiStatus>,
}

/// Mock of the `EFI_BOOT_SERVICE.CheckEvent` C API in test environment.
extern "C" fn check_event(_: EfiEvent) -> EfiStatus {
    EFI_CALL_TRACES.with(|traces| {
        let trace = &mut traces.borrow_mut().check_event_trace;
        trace.outputs.pop_front().unwrap()
    })
}

/// A test wrapper that sets up a system table, image handle and runs a test function like it
/// is an EFI application.
/// TODO(300168989): Investigate using procedural macro to generate test that auto calls this.
pub fn run_test(func: fn(EfiHandle, *mut EfiSystemTable) -> ()) {
    // Reset all traces
    EFI_CALL_TRACES.with(|trace| {
        *trace.borrow_mut() = Default::default();
    });

    let mut systab: EfiSystemTable = Default::default();
    let mut boot_services: EfiBootService = Default::default();

    boot_services.free_pool = Some(free_pool);
    boot_services.open_protocol = Some(open_protocol);
    boot_services.close_protocol = Some(close_protocol);
    boot_services.locate_handle_buffer = Some(locate_handle_buffer);
    boot_services.get_memory_map = Some(get_memory_map);
    boot_services.exit_boot_services = Some(exit_boot_services);
    boot_services.create_event = Some(create_event);
    boot_services.close_event = Some(close_event);
    boot_services.check_event = Some(check_event);
    systab.boot_services = &mut boot_services as *mut _;
    let image_handle: usize = 1234; // Don't care.

    func(image_handle as EfiHandle, &mut systab as *mut _);

    // Reset all traces
    EFI_CALL_TRACES.with(|trace| {
        *trace.borrow_mut() = Default::default();
    });
}

/// Get the pointer to an object as an EfiHandle type.
fn as_efi_handle<T>(val: &mut T) -> EfiHandle {
    val as *mut T as *mut _
}
