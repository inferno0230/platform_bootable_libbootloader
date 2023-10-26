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

use core::arch::asm;

#[derive(Debug, PartialEq)]
pub enum ExceptionLevel {
    EL0,
    EL1,
    EL2,
    EL3,
}

pub fn current_el() -> ExceptionLevel {
    let mut el: u64;
    // SAFETY: Arm64 assembly code to read current exception level. Nothing is modified and should
    // be no risk.
    unsafe {
        asm!(
            "mrs {el}, CurrentEL",
            el = out(reg) el,
        );
    }
    el = (el >> 2) & 3;
    match el {
        0 => ExceptionLevel::EL0,
        1 => ExceptionLevel::EL1,
        2 => ExceptionLevel::EL2,
        3 => ExceptionLevel::EL3,
        _ => panic!(),
    }
}

pub fn jump_linux_el2_or_lower(kernel: &[u8], fdt: &[u8]) {
    // If we are already in EL2 or lower, simply pass `fdt` address as the first argument and jump
    // to the kernel directly.

    // SAFETY: OS hand-off.
    assert_ne!(current_el(), ExceptionLevel::EL3);
    unsafe {
        asm!(
            "mov x0, {fdt}",
            "br {ep}",
            ep = in(reg) kernel.as_ptr() as usize,
            fdt = in(reg) fdt.as_ptr() as usize,
        );
    }
}
