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

#![cfg_attr(not(test), no_std)]

use core::ffi::c_void;
use core::ptr;

use opendice_android_bindgen::{DiceAndroidMainFlow, DiceInputValues};

mod error;
use error::{check_result, Result};

/// Executes the main Android DICE flow.
///
/// Given a full set of input values along with the current DICE chain and CDI values,
/// computes the next CDI values and matching updated DICE chain.
pub fn bcc_main_flow() -> Result<usize> {
    let context: *mut c_void = ptr::null_mut();
    let current_cdi_attest: *const u8 = ptr::null();
    let current_cdi_seal: *const u8 = ptr::null();
    let current_chain: *const u8 = ptr::null();
    let current_chain_len: usize = 0;
    let input_values: *const DiceInputValues = ptr::null();
    let next_chain_len: usize = 0;
    let next_chain: *mut u8 = ptr::null_mut();
    let next_chain_size: *mut usize = ptr::null_mut();
    let next_cdi_attest: *mut u8 = ptr::null_mut();
    let next_cdi_seal: *mut u8 = ptr::null_mut();

    // SAFETY: `DiceAndroidMainFlow` only reads the `current_chain` and CDI values and writes
    // to `next_chain` and next CDI values within its bounds. It also reads `input_values` as a
    // constant input and doesn't store any pointer.
    // The first argument is a pointer to a valid |DiceContext_| object for multi-alg open-dice
    // and a null pointer otherwise.
    check_result(
        unsafe {
            DiceAndroidMainFlow(
                context,
                current_cdi_attest,
                current_cdi_seal,
                current_chain,
                current_chain_len,
                input_values,
                next_chain_len,
                next_chain,
                next_chain_size,
                next_cdi_attest,
                next_cdi_seal,
            )
        },
        0,
    )?;

    Ok(0)
}
