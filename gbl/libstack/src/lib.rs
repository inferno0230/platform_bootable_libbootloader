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

//! # Library for stack protection mechanisms.

#![no_std]

use core::panic;

// Note: in order to provide real security,
// `__stack_chk_guard` and `__security_cookie` must be set to random, dynamic
// values at runtime.
//
// Setting these variables within a UEFI application is a work in progress.
// The fragile (but straightforward) approach is to require that the application
// set these values manually after loading an RNG driver but before running
// any other code.
//
// This precludes doing anything with pre-main code because of the relative
// heaviness of interacting with an RNG driver or a UEFI protocol.
//
// The ideal solution would be for there to be stack canary support in the
// UEFI loader. On an OS booted system the OS loader is capable of reading
// the object header and inserting random (often null-terminated) word.
//
// On the other hand, a zero-valued canary is better than nothing.

#[allow(non_upper_case_globals)]
#[no_mangle]
/// Stack check guard
pub static mut __stack_chk_guard: usize = 0;

#[allow(non_upper_case_globals)]
#[no_mangle]
/// Security cookie
pub static mut __security_cookie: usize = 0;

/// Stack check failure
#[no_mangle]
pub extern "C" fn __stack_chk_fail() {
    panic!("Stack overflow check failed.\n");
}

/// Stack cookie checker
#[no_mangle]
pub extern "C" fn __security_check_cookie(cookie: usize) {
    unsafe {
        if cookie == __security_cookie {
            return;
        }
    }
    panic!("Stack overflow cookie check failed.\n");

    #[allow(unreachable_code)]
    loop {}
}
