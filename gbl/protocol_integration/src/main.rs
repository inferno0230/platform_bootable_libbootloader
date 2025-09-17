// Copyright 2025, The Android Open Source Project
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

//! Integration test to verify existence of required and optional protocols.
//! Checks that if a protocol is present its methods and pointer fields are not null.
//!
//! Note: Most protocol methods are not called during the integration test,
//!       especially methods that modify persistent state.
//!
//! Note: Verifying method correctness is beyond the scope of these tests.
//!       Implementation codebases are better equipped to maintain unit and
//!       integration tests to verify method correctness.

#![no_std]
#![no_main]

extern crate alloc;

use alloc::{ffi::CString, vec, vec::Vec};
use core::fmt::Write;
use efi::{
    efi_println,
    hash2::{HashAlgorithm, Hasher, Sha256, Sha512},
    initialize, panic,
    protocol::{
        block_io::BlockIoProtocol,
        block_io2::BlockIo2Protocol,
        device_path::{DevicePathProtocol, DevicePathToTextProtocol},
        dt_fixup::DtFixupProtocol,
        erase_block::EraseBlockProtocol,
        gbl_efi_ab_slot::GblABSlotProtocol,
        gbl_efi_avb::GblAvbProtocol,
        gbl_efi_avf::GblAvfProtocol,
        gbl_efi_boot_memory::GblBootMemoryProtocol,
        gbl_efi_debug::GblDebugProtocol,
        gbl_efi_fastboot::GblFastbootProtocol,
        gbl_efi_fastboot_transport::GblFastbootTransportProtocol,
        gbl_efi_os_configuration::GblOsConfigurationProtocol,
        loaded_image::LoadedImageProtocol,
        random_number_generator::RandomNumberGeneratorProtocol,
        simple_text_input::SimpleTextInputProtocol,
        simple_text_output::SimpleTextOutputProtocol,
        timestamp::TimestampProtocol,
        Protocol, ProtocolImpl,
    },
    utils::wait,
    EfiAllocator, EfiEntry,
};
use efi_types::{EfiSystemTable, GblEfiAvbPartition};
use gbl_async::block_on;
use liberror::{Error, Result};
use libgbl::android_boot::STANDARD_PARTITIONS;
use zerocopy::{FromZeros, IntoBytes};

/// Pull in the sysdeps required by libavb so the linker can find them.
extern crate avb_sysdeps;
/// Pull in the sysdeps required by boringssl so the linker can find them.
extern crate boringssl_sysdeps;

use boringssl_bindgen::{SHA256, SHA512};

#[panic_handler]
fn handle_panic(p_info: &core::panic::PanicInfo) -> ! {
    panic(p_info)
}

#[no_mangle]
#[global_allocator]
static mut EFI_GLOBAL_ALLOCATOR: EfiAllocator = EfiAllocator::new();

type TestEntry = (fn(&EfiEntry) -> Result<()>, &'static str);

macro_rules! test_entry {
    ($fn_name:ident) => {
        ($fn_name, stringify!($fn_name))
    };
}

macro_rules! field_check {
    ($protocol:ident, $field:ident) => {{
        if $protocol.interface().$field.is_none() {
            efi_println!($protocol.efi_entry(), "field is null: $field");
            Err(Error::InvalidInput)
        } else {
            Ok(())
        }
    }};
    ($protocol:ident, $( $field:ident ),+ $(,)?) => {{
        let mut res = Ok(());
        $(
            if let Err(e) = field_check!($protocol, $field) {
                res = Err(e);
            }
        )*

        res
    }};
}

fn get_short_typename<T>() -> &'static str {
    let typename = core::any::type_name::<T>();
    typename.rsplit_once("::").unwrap_or(("", typename)).1
}

fn expect_one_handle_for_protocol<'a, P: ProtocolImpl>(
    entry: &'a EfiEntry,
) -> Result<Protocol<'a, P>> {
    let boot_services = entry.system_table().boot_services();
    let handles = boot_services.locate_handle_buffer_by_protocol::<P>()?;
    let mut iter = handles.handles().iter();

    match iter.next() {
        None => {
            efi_println!(entry, "No handles found for protocol '{}", get_short_typename::<P>());
            Err(Error::InvalidInput)
        }
        Some(handle) => {
            match iter.next() {
                // Exactly one handle.
                None => boot_services.open_protocol::<P>(*handle).inspect_err(|_| {
                    efi_println!(entry, "Error opening protocol: {}", get_short_typename::<P>())
                }),
                Some(_) => {
                    efi_println!(
                        entry,
                        "Expected exactly one handle for protocol '{}', found {}",
                        get_short_typename::<P>(),
                        handles.handles().len()
                    );
                    Err(Error::InvalidInput)
                }
            }
        }
    }
}

fn test_simple_text_output(entry: &EfiEntry) -> Result<()> {
    let mut protocol =
        entry.system_table().boot_services().find_first_and_open::<SimpleTextOutputProtocol>()?;

    protocol.reset(false)?;
    write!(protocol, "Test string for SimpleTextOutputProtocol\n")?;

    Ok(())
}

fn test_block_io(entry: &EfiEntry) -> Result<()> {
    let boot_services = entry.system_table().boot_services();
    let block_dev_handles = boot_services.locate_handle_buffer_by_protocol::<BlockIoProtocol>()?;

    let mut res = Ok(());
    for (i, handle) in block_dev_handles.handles().iter().enumerate() {
        let Ok(block_io) = boot_services.open_protocol::<BlockIoProtocol>(*handle) else {
            efi_println!(
                entry,
                "Error opening protocol on handle '{}': {}",
                i,
                stringify!(BlockIoProtocol)
            );
            res = Err(Error::InvalidInput);
            continue;
        };

        efi_println!(entry, "Checking fields for {}th block_io dev handle", i);
        if let Err(e) = field_check!(block_io, reset, read_blocks, write_blocks, flush_blocks) {
            res = Err(e);
        }

        // Non-function pointers are represented as pointers, which can be NULL,
        // but for some reason bindgen turns function pointers into Options.
        // BlockIO `media` is one of the few non-function pointers, so just special case
        // it instead of complicating the `field_check!` macro.
        if block_io.interface().media == core::ptr::null_mut() {
            efi_println!(entry, "field is null: media");
            res = Err(Error::InvalidInput);
        }
    }
    res
}

fn test_random_number_generator(entry: &EfiEntry) -> Result<()> {
    let protocol = entry
        .system_table()
        .boot_services()
        .find_first_and_open::<RandomNumberGeneratorProtocol>()?;
    protocol.get_rng::<u64>().map(|_| ())
}

#[cfg(target_arch = "riscv64")]
fn test_riscv_boot_protocol(entry: &EfiEntry) -> Result<()> {
    use efi::protocol::riscv::RiscvBootProtocol;

    let protocol = expect_one_handle_for_protocol::<RiscvBootProtocol>(entry)?;
    protocol.get_boot_hartid().map(|_| ())
}

fn test_gbl_avb(entry: &EfiEntry) -> Result<()> {
    let protocol = expect_one_handle_for_protocol::<GblAvbProtocol>(entry)?;

    const PARTITION_MAX_LEN: usize = 29;
    let mut partition_owner = [[0u8; PARTITION_MAX_LEN]; STANDARD_PARTITIONS.len()];

    let mut partitions: Vec<GblEfiAvbPartition> = partition_owner
        .iter_mut()
        .map(|p| GblEfiAvbPartition { base_name_len: p.len(), base_name: p.as_mut_ptr() })
        .collect();

    // SAFETY:
    // * The preconditions for `partitions` have been met.
    let mut res = unsafe { protocol.read_partitions_to_verify(partitions.as_mut_slice()) }
        .map(|_| ())
        .inspect_err(|_| efi_println!(entry, "Call to 'read_partitions_to_verify' failed"));

    if let Err(e) = protocol.read_device_status().map(|_| ()) {
        efi_println!(entry, "Call to 'read_device_status' failed");
        res = Err(e);
    }

    if let Err(e) = field_check!(
        protocol,
        validate_vbmeta_public_key,
        read_rollback_index,
        write_rollback_index,
        read_persistent_value,
        write_persistent_value,
        handle_verification_result
    ) {
        res = Err(e);
    }

    res
}

fn test_all_required_protocols(entry: &EfiEntry) -> Result<()> {
    let tests: &[TestEntry] = &[
        test_entry!(test_simple_text_output),
        test_entry!(test_block_io),
        test_entry!(test_random_number_generator),
        #[cfg(target_arch = "riscv64")]
        test_entry!(test_riscv_boot_protocol),
        test_entry!(test_gbl_avb),
    ];

    let mut res = Ok(());
    efi_println!(entry, "Running tests on required protocols");
    for (test, name) in tests {
        if let Err(e) = test(entry) {
            efi_println!(entry, "Test failed: {}", name);
            res = Err(e);
        } else {
            efi_println!(entry, "Test passed: {}", name);
        }
    }

    res
}

fn test_block_io2(entry: &EfiEntry) -> Result<()> {
    let boot_services = entry.system_table().boot_services();
    let block_dev_handles = boot_services.locate_handle_buffer_by_protocol::<BlockIo2Protocol>()?;

    let mut res = Ok(());

    for (i, handle) in block_dev_handles.handles().iter().enumerate() {
        let Ok(block_io2) = boot_services.open_protocol::<BlockIo2Protocol>(*handle) else {
            efi_println!(
                entry,
                "Error opening protocol on handle '{}': {}",
                i,
                stringify!(BlockIoProtocol)
            );
            res = Err(Error::InvalidInput);
            continue;
        };

        efi_println!(entry, "Checking fields for {}th block_io2 dev handle", i);
        if let Err(e) =
            field_check!(block_io2, reset, read_blocks_ex, write_blocks_ex, flush_blocks_ex)
        {
            res = Err(e);
        }

        if block_io2.interface().media == core::ptr::null_mut() {
            efi_println!(entry, "field is null: media");
            res = Err(Error::InvalidInput);
        }
    }

    res
}

fn test_erase_block(entry: &EfiEntry) -> Result<()> {
    let boot_services = entry.system_table().boot_services();
    let block_dev_handles =
        boot_services.locate_handle_buffer_by_protocol::<EraseBlockProtocol>()?;

    let mut res = Ok(());
    for (i, handle) in block_dev_handles.handles().iter().enumerate() {
        let Ok(erase_block) = boot_services.open_protocol::<EraseBlockProtocol>(*handle) else {
            efi_println!(
                entry,
                "Error opening protocol on handle '{}: {}",
                i,
                stringify!(EraseBlockProtocol)
            );
            res = Err(Error::InvalidInput);
            continue;
        };

        efi_println!(entry, "Checking fields for {}th erase_block dev handle", i);
        if let Err(e) = field_check!(erase_block, erase_blocks) {
            res = Err(e);
        }
    }

    res
}

fn test_gbl_ab_slot(entry: &EfiEntry) -> Result<()> {
    let protocol = expect_one_handle_for_protocol::<GblABSlotProtocol>(entry)?;

    let mut res = Ok(());

    let boot_data = protocol
        .load_boot_data()
        .inspect_err(|_| efi_println!(entry, "Could not load slot data"))?;
    for i in 0..boot_data.slot_count {
        if let Err(e) = protocol.get_slot_info(i) {
            efi_println!(entry, "Could not load info for slot: {}", i);
            res = Err(e);
        }
    }

    if let Err(e) = protocol.get_current_slot() {
        efi_println!(entry, "Could not get current slot");
        res = Err(e);
    }

    if let Err(e) = protocol.get_boot_mode() {
        efi_println!(entry, "Could not get boot mode");
        res = Err(e);
    }

    if let Err(e) = field_check!(
        protocol,
        set_active_slot,
        set_slot_unbootable,
        reinitialize,
        set_boot_mode,
        flush
    ) {
        res = Err(e);
    }

    res
}

fn test_gbl_avf(entry: &EfiEntry) -> Result<()> {
    let protocol = expect_one_handle_for_protocol::<GblAvfProtocol>(entry)?;

    field_check!(protocol, read_vendor_dice_handover, read_secretkeeper_public_key)
}

fn test_gbl_boot_memory(entry: &EfiEntry) -> Result<()> {
    let protocol = expect_one_handle_for_protocol::<GblBootMemoryProtocol>(entry)?;

    field_check!(protocol, get_partition_buffer, sync_partition_buffer, get_boot_buffer)
}

fn test_gbl_debug(entry: &EfiEntry) -> Result<()> {
    let protocol = expect_one_handle_for_protocol::<GblDebugProtocol>(entry)?;

    field_check!(protocol, fatal_error)
}

fn test_gbl_fastboot(entry: &EfiEntry) -> Result<()> {
    let protocol = expect_one_handle_for_protocol::<GblFastbootProtocol>(entry)?;

    let mut vars: Vec<Vec<CString>> = vec![];
    let _ = protocol
        .get_var_all(|args, _| vars.push(args.iter().map(|a| CString::from(*a)).collect()))
        .inspect_err(|_| efi_println!(entry, "get_var_all failed"));

    let mut res = if let Some(args) = vars.pop() {
        let mut buf = [0u8; 32];
        protocol
            .get_var(args[0].as_c_str(), args[1..].iter().map(|a| a.as_c_str()), &mut buf)
            .map(|_| ())
    } else {
        efi_println!(entry, "No fastboot variables defined");
        Err(Error::NotFound)
    };

    // Anything that modifies persistent state is not something we really want to run.
    if let Err(e) = field_check!(
        protocol,
        run_oem_function,
        get_staged,
        set_lock,
        get_lock,
        vendor_erase,
        should_stop_in_fastboot,
        is_command_allowed,
        start_local_session,
        update_local_session,
        close_local_session
    ) {
        res = Err(e);
    }

    res
}

fn test_gbl_fastboot_transport(entry: &EfiEntry) -> Result<()> {
    let boot_services = entry.system_table().boot_services();
    let transport_handles =
        boot_services.locate_handle_buffer_by_protocol::<GblFastbootTransportProtocol>()?;

    let mut res = Ok(());
    for (i, handle) in transport_handles.handles().iter().enumerate() {
        let Ok(transport) = boot_services.open_protocol::<GblFastbootTransportProtocol>(*handle)
        else {
            efi_println!(
                entry,
                "Error opening protocol on handle '{}': {}",
                i,
                stringify!(GblFastbootTransportProtocol)
            );
            res = Err(Error::InvalidInput);
            continue;
        };

        if let Err(e) = field_check!(transport, start, stop, receive, send, flush) {
            res = Err(e);
        }
    }

    res
}

fn test_gbl_os_configuration(entry: &EfiEntry) -> Result<()> {
    let protocol = expect_one_handle_for_protocol::<GblOsConfigurationProtocol>(entry)?;

    field_check!(protocol, fixup_bootconfig, select_device_trees, select_fit_configuration)
}

fn test_dt_fixup(entry: &EfiEntry) -> Result<()> {
    let protocol = expect_one_handle_for_protocol::<DtFixupProtocol>(entry)?;

    field_check!(protocol, fixup)
}

fn test_hash2(entry: &EfiEntry) -> Result<()> {
    const TEST_STRING: &'static str = "Sphinx of black quartz, judge my vow!";
    let mut res = Ok(());

    type SslHash = unsafe extern "C" fn(*const u8, usize, *mut u8) -> *mut u8;

    // SAFETY:
    // * It is the caller's responsibility to select `ssl_hash` such that it
    //   expects a digest of size `Algo::DigestType`.
    unsafe fn hasher_helper<Algo: HashAlgorithm>(
        entry: &EfiEntry,
        ssl_hash: SslHash,
    ) -> Result<()> {
        let mut hasher = Hasher::<Algo>::new(entry)
            .inspect_err(|_| efi_println!(entry, "Hash2 protocol not supported"))?;

        hasher
            .update(TEST_STRING.as_bytes())
            .inspect_err(|_| efi_println!(entry, "Failed to update hash"))?;
        let digest =
            hasher.finalize().inspect_err(|_| efi_println!(entry, "Failed to finalize hash"))?;

        let mut reference_digest: Algo::DigestType = FromZeros::new_zeroed();
        // Safety:
        // * `TEST_STRING` is a static variable. It is always safe to reference.
        // * `reference_digest` is an output parameter. It is not retained.
        // * It is the caller's responsibility to make sure that reference digest
        //   is the correct size for `ssl_hash`.
        let _ = unsafe {
            ssl_hash(
                TEST_STRING.as_ptr(),
                TEST_STRING.len(),
                reference_digest.as_mut_bytes().as_mut_ptr(),
            )
        };

        if digest == reference_digest {
            Ok(())
        } else {
            efi_println!(entry, "Digest mismatch");
            Err(Error::BadChecksum)
        }
    }

    // Safety:
    // * BoringSSL's SHA256 expects a digest of the same size as Sha256::DigestType
    if let Err(e) = unsafe { hasher_helper::<Sha256>(entry, SHA256) } {
        efi_println!(entry, "Sha256 hash failed");
        res = Err(e);
    }

    // Safety:
    // * BoringSSL's SHA512 expects a digest of the same size as Sha512::DigestType
    if let Err(e) = unsafe { hasher_helper::<Sha512>(entry, SHA512) } {
        efi_println!(entry, "Sha512 hash failed");
        res = Err(e);
    }

    res
}

fn test_device_path(entry: &EfiEntry) -> Result<()> {
    let boot_services = entry.system_table().boot_services();
    let protocol = boot_services
        .open_protocol::<LoadedImageProtocol>(entry.image_handle())
        .inspect_err(|_| {
            efi_println!(entry, "Optional protocol not found: {}", stringify!(LoadedImageProtocol))
        })?;
    let mut res = field_check!(protocol, unload);

    if let Err(e) = boot_services.open_protocol::<DevicePathProtocol>(protocol.device_handle()) {
        efi_println!(entry, "{} not bound on loaded image", stringify!(DevicePathProtocol));
        res = Err(e);
    }

    let Ok(dev_path_to_text) = boot_services.find_first_and_open::<DevicePathToTextProtocol>()
    else {
        efi_println!(
            entry,
            "Optional protocol not found: {}",
            stringify!(DevicePathToTextProtocol)
        );
        return res;
    };

    if let Err(e) =
        field_check!(dev_path_to_text, convert_device_node_to_text, convert_device_path_to_text)
    {
        res = Err(e);
    }

    res
}

fn test_simple_text_input(entry: &EfiEntry) -> Result<()> {
    let protocol = entry
        .system_table()
        .boot_services()
        .find_first_and_open::<SimpleTextInputProtocol>()
        .inspect_err(|_| {
            efi_println!(
                entry,
                "Optional protocol not found: {}",
                stringify!(SimpleTextInputProtocol)
            )
        })?;

    let mut res =
        protocol.reset(false).inspect_err(|_| efi_println!(entry, "Failed to reset console in"));
    if let Err(e) = protocol.read_key_stroke() {
        efi_println!(entry, "Failed to read keystroke beyond no keystroke being there");
        res = Err(e);
    }

    res
}

fn test_timestamp(entry: &EfiEntry) -> Result<()> {
    let protocol = entry
        .system_table()
        .boot_services()
        .find_first_and_open::<TimestampProtocol>()
        .inspect_err(|_| {
            efi_println!(entry, "Optional protcol not found: {}", stringify!(TimestampProtocol))
        })?;

    let _ = protocol
        .get_timestamp()
        .inspect_err(|_| efi_println!(entry, "No implementation for `get_timestamp`"))?;

    protocol
        .get_properties()
        .map(|_| ())
        .inspect_err(|_| efi_println!(entry, "Failed to get timestamp properties"))
}

fn test_all_optional_protocols(entry: &EfiEntry) -> Result<()> {
    let tests: &[TestEntry] = &[
        test_entry!(test_block_io2),
        test_entry!(test_dt_fixup),
        test_entry!(test_device_path),
        test_entry!(test_erase_block),
        test_entry!(test_gbl_ab_slot),
        test_entry!(test_gbl_avf),
        test_entry!(test_gbl_boot_memory),
        test_entry!(test_gbl_debug),
        test_entry!(test_gbl_fastboot),
        test_entry!(test_gbl_fastboot_transport),
        test_entry!(test_gbl_os_configuration),
        test_entry!(test_hash2),
        test_entry!(test_simple_text_input),
        test_entry!(test_timestamp),
    ];

    let mut res = Ok(());
    efi_println!(entry, "Running tests on optional protocols");
    for (test, name) in tests {
        if let Err(e) = test(entry) {
            efi_println!(entry, "Test failed: {}", name);
            res = Err(e);
        } else {
            efi_println!(entry, "Test passed: {}", name);
        }
    }

    res
}

/// Driver for the integration test application
#[no_mangle]
pub unsafe extern "C" fn efi_main(
    image_handle: *mut core::ffi::c_void,
    systab_ptr: *mut EfiSystemTable,
) -> efi_types::EfiStatus {
    // SAFETY:
    // * caller provides valid `image_handle` and `systab_ptr` objects
    // * we only call `initialize()` once
    let entry = unsafe { initialize(image_handle, systab_ptr) }.unwrap();
    efi_println!(&entry, "Running GBL UEFI integration test");

    let res = test_all_required_protocols(&entry)
        .inspect_err(|_| efi_println!(&entry, "REQUIRED TEST FAILED"));

    let _ = test_all_optional_protocols(&entry)
        .inspect_err(|_| efi_println!(&entry, "OPTIONAL TEST FAILED"));

    // Quick check for visual
    let _ = block_on(wait(&entry, core::time::Duration::from_secs(5)));

    // Only fail if the required protocol tests have failed.
    if res.is_ok() {
        efi_types::EFI_STATUS_SUCCESS
    } else {
        efi_types::EFI_STATUS_PROTOCOL_ERROR
    }
}
