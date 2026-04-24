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

//! This is a wrapper for libopendice.

// TODO: As this was pulled in from Virtualization (libs/dice/open_dice/src/bcc.rs), move common
// Rust wrapper code to external open dice repo.

#![cfg_attr(not(test), no_std)]

use core::ffi::CStr;
use core::ptr;
use opendice_android_bindgen::{
    CborIn, CborReadArray, CborReadBstr, CborReadInt, CborReadMap, CborReadResult, CborReadSkip,
    DiceAndroidConfigValues, DiceAndroidFormatConfigDescriptor, DiceAndroidHandoverMainFlow,
    DICE_ANDROID_CONFIG_COMPONENT_NAME, DICE_ANDROID_CONFIG_COMPONENT_VERSION,
    DICE_ANDROID_CONFIG_RESETTABLE, DICE_ANDROID_CONFIG_RKP_VM_MARKER,
    DICE_ANDROID_CONFIG_SECURITY_VERSION,
};
use opendice_cbor_bindgen::{
    kCoseAlgEdDsa, kCoseAlgEs256, kCoseAlgEs384, DiceContext, DiceKeyAlgorithm,
};

mod clear_memory;

pub mod dice;
use dice::InputValues;

pub use dice::dice_android_main_flow;

pub mod error;
use error::{check_result, Result};

/// Extracts the COSE algorithm from the last DICE node in the BCC chain.
///
/// The BCC chain is a CBOR array: [root_pubkey, cert1, cert2, ...]
/// Each cert is a COSE_Sign1: [protected_bstr, unprotected, payload, signature]
/// The protected_bstr contains a CBOR map: {1: alg_id}
fn extract_algorithm_from_chain(bcc: &[u8]) -> Result<DiceKeyAlgorithm> {
    let mut cbor_in = CborIn { buffer: bcc.as_ptr(), buffer_size: bcc.len(), cursor: 0 };

    // Read the BCC array.
    // SAFETY: cbor_in points to a valid CBOR-encoded BCC chain within `bcc`.
    // CborReadArray reads from the buffer and writes the element count to num_elements.
    let mut num_elements: usize = 0;
    if unsafe { CborReadArray(&mut cbor_in, &mut num_elements) }
        != CborReadResult::CBOR_READ_RESULT_OK
    {
        return Err(error::DiceError::InvalidInput);
    }
    if num_elements < 2 {
        return Err(error::DiceError::InvalidInput);
    }

    // Skip all elements except the last one (the most recent certificate).
    for _ in 0..num_elements - 1 {
        // SAFETY: cbor_in cursor points to the next unread element in a valid CBOR array.
        // CborReadSkip advances the cursor past the current element without interpreting it.
        if unsafe { CborReadSkip(&mut cbor_in) } != CborReadResult::CBOR_READ_RESULT_OK {
            return Err(error::DiceError::InvalidInput);
        }
    }

    // Read the last COSE_Sign1 array: [protected_bstr, unprotected, payload, signature].
    // SAFETY: cbor_in cursor points to the last element of the BCC array (a valid COSE_Sign1).
    let mut cose_elements: usize = 0;
    if unsafe { CborReadArray(&mut cbor_in, &mut cose_elements) }
        != CborReadResult::CBOR_READ_RESULT_OK
    {
        return Err(error::DiceError::InvalidInput);
    }

    // Read the protected bstr (first element of COSE_Sign1).
    // SAFETY: cbor_in points to a valid COSE_Sign1 structure; CborReadBstr reads
    // the protected header as a byte string and writes its pointer and size.
    let mut protected_size: usize = 0;
    let mut protected_ptr: *const u8 = core::ptr::null();
    if unsafe { CborReadBstr(&mut cbor_in, &mut protected_size, &mut protected_ptr) }
        != CborReadResult::CBOR_READ_RESULT_OK
    {
        return Err(error::DiceError::InvalidInput);
    }

    // Parse the protected map: {1: alg_id}.
    // SAFETY: protected_ptr and protected_size are the values just written by CborReadBstr.
    // They point into the original `bcc` buffer which is still valid for the lifetime of this call.
    let mut protected_in = CborIn { buffer: protected_ptr, buffer_size: protected_size, cursor: 0 };

    // SAFETY: protected_in points to a valid CBOR map (the protected header).
    let mut map_pairs: usize = 0;
    if unsafe { CborReadMap(&mut protected_in, &mut map_pairs) }
        != CborReadResult::CBOR_READ_RESULT_OK
    {
        return Err(error::DiceError::InvalidInput);
    }

    let mut label: i64 = 0;
    let mut alg: i64 = 0;
    // Find the algorithm label (1).
    for _ in 0..map_pairs {
        // SAFETY: protected_in points to a valid CBOR map with remaining unread pairs.
        if unsafe { CborReadInt(&mut protected_in, &mut label) }
            != CborReadResult::CBOR_READ_RESULT_OK
        {
            return Err(error::DiceError::InvalidInput);
        }
        // SAFETY: protected_in cursor is positioned at the value for the just-read label.
        if unsafe { CborReadInt(&mut protected_in, &mut alg) }
            != CborReadResult::CBOR_READ_RESULT_OK
        {
            return Err(error::DiceError::InvalidInput);
        }
        if label == 1 {
            break;
        }
    }

    // Map COSE algorithm to DiceKeyAlgorithm.
    if alg == kCoseAlgEs256 {
        Ok(DiceKeyAlgorithm::kDiceKeyAlgorithmP256)
    } else if alg == kCoseAlgEs384 {
        Ok(DiceKeyAlgorithm::kDiceKeyAlgorithmP384)
    } else if alg == kCoseAlgEdDsa {
        Ok(DiceKeyAlgorithm::kDiceKeyAlgorithmEd25519)
    } else {
        Err(error::DiceError::UnsupportedKeyAlgorithm)
    }
}

/// Executes the main Android DICE handover flow.
///
/// A handover combines the DICE chain and CDIs in a single CBOR object.
/// This function takes the current boot stage's handover bundle and produces a
/// bundle for the next stage.
pub fn dice_android_handover_main_flow(
    current_handover: &[u8],
    input_values: &InputValues,
    next_handover: &mut [u8],
) -> Result<usize> {
    // Parse the current handover to extract the algorithm from the last DICE node.
    let bcc_handover = dice::bcc_handover_parse(current_handover)?;
    let algorithm = match bcc_handover.bcc {
        Some(bcc) => extract_algorithm_from_chain(bcc)?,
        None => DiceKeyAlgorithm::kDiceKeyAlgorithmP256,
    };
    let mut dice_context =
        DiceContext { authority_algorithm: algorithm, subject_algorithm: algorithm };

    let mut next_handover_size = 0;
    check_result(
        // SAFETY: The function only reads `current_handover` and writes to `next_handover`
        // within its bounds,
        // It also reads `input_values` as a constant input and doesn't store any pointer.
        unsafe {
            DiceAndroidHandoverMainFlow(
                &mut dice_context as *mut opendice_cbor_bindgen::DiceContext
                    as *mut core::ffi::c_void,
                current_handover.as_ptr(),
                current_handover.len(),
                input_values.as_ptr(),
                next_handover.len(),
                next_handover.as_mut_ptr(),
                &mut next_handover_size,
            )
        },
        next_handover_size,
    )?;

    Ok(next_handover_size)
}

/// Contains the input values used to construct the Android Profile for DICE
/// configuration descriptor.
#[derive(Debug, Default)]
pub struct DiceAndroidConfig<'a> {
    /// Name of the component.
    pub component_name: Option<&'a CStr>,
    /// Version of the component.
    pub component_version: Option<u64>,
    /// Whether the key changes on factory reset.
    pub resettable: bool,
    /// Monotonically increasing version of the component.
    pub security_version: Option<u64>,
    /// Whether the component can take part in running the RKP VM.
    pub rkp_vm_marker: bool,
}

/// Formats a configuration descriptor following the Android Profile for DICE specification.
/// See <https://pigweed.googlesource.com/open-dice/+/refs/heads/main/docs/android.md>.
pub fn dice_android_format_config_descriptor(
    values: &DiceAndroidConfig,
    buffer: &mut [u8],
) -> Result<usize> {
    let mut configs = 0;

    let component_name = values.component_name.map_or(ptr::null(), |name| {
        configs |= DICE_ANDROID_CONFIG_COMPONENT_NAME;
        name.as_ptr()
    });
    let component_version = values.component_version.map_or(0, |version| {
        configs |= DICE_ANDROID_CONFIG_COMPONENT_VERSION;
        version
    });
    if values.resettable {
        configs |= DICE_ANDROID_CONFIG_RESETTABLE;
    }
    let security_version = values.security_version.map_or(0, |version| {
        configs |= DICE_ANDROID_CONFIG_SECURITY_VERSION;
        version
    });
    if values.rkp_vm_marker {
        configs |= DICE_ANDROID_CONFIG_RKP_VM_MARKER;
    }

    let values =
        DiceAndroidConfigValues { configs, component_name, component_version, security_version };

    let mut buffer_size = 0;
    check_result(
        // SAFETY: The function writes to the buffer, within the given bounds, and only reads the
        // input values. It writes its result to buffer_size.
        unsafe {
            DiceAndroidFormatConfigDescriptor(
                &values,
                buffer.len(),
                buffer.as_mut_ptr(),
                &mut buffer_size,
            )
        },
        buffer_size,
    )?;
    Ok(buffer_size)
}
