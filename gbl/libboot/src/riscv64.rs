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

/// Function pointer type for a RISCV Linux kernel entry.
/// First argumnet is boot hart id, second is FDT blob address.
type KernelEntry = unsafe extern "C" fn(usize, usize) -> ();

/// Boots a Linux kernel with the given boot hard ID and FDT blob.
///
/// # SAFETY
///
/// Caller must ensure that `kernel` contains a valid Linux kernel.
pub unsafe fn jump_linux(kernel: &[u8], boot_hart_id: usize, fdt: &[u8]) {
    let entry_point: KernelEntry = core::mem::transmute(kernel.as_ptr());
    entry_point(boot_hart_id, fdt.as_ptr() as usize);
}
