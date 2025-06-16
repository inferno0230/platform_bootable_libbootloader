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
//
// OS-free CPUID implementation for aarch64, intended for use in UEFI.

#include <internal.h>

// Note: we cannot use boringssl's "crypto/crypto.cc" to define OPENSSL_init_cpuid
//       et al. because it assumes more OS support than will be available in UEFI.
//       Just redefine the symbols we actually need and let the linker take care
//       of the rest.

#if defined(OPENSSL_UEFI) && defined(OPENSSL_AARCH64) && \
    !defined(OPENSSL_STATIC_ARMCAP) && !defined(OPENSSL_NO_ASM)

__attribute__((visibility("hidden"))) uint32_t OPENSSL_armcap_P = 0;

uint32_t OPENSSL_get_armcap(void) {
  OPENSSL_init_cpuid();
  return OPENSSL_armcap_P;
}

void OPENSSL_cpuid_setup(void) {
  uint64_t proc_features;
  __asm__ volatile("mrs %0, ID_AA64ISAR0_EL1" : "=r"(proc_features));

  OPENSSL_armcap_P |= ARMV7_NEON;

  // See
  // https://developer.arm.com/documentation/ddi0595/2020-12/AArch64-Registers/ID-AA64ISAR0-EL1--AArch64-Instruction-Set-Attribute-Register-0
  if ((proc_features >> 4) & 0b1) {
    OPENSSL_armcap_P |= ARMV8_AES;
  } else if ((proc_features >> 4) & 0b10) {
    OPENSSL_armcap_P |= ARMV8_AES;
    OPENSSL_armcap_P |= ARMV8_PMULL;
  }

  if ((proc_features >> 8) & 0b1) {
    OPENSSL_armcap_P |= ARMV8_SHA1;
  }

  if ((proc_features >> 12) & 0b1) {
    OPENSSL_armcap_P |= ARMV8_SHA256;
  } else if ((proc_features >> 12) & 0b10) {
    OPENSSL_armcap_P |= ARMV8_SHA256;
    OPENSSL_armcap_P |= ARMV8_SHA512;
  }
}

static CRYPTO_once_t once = CRYPTO_ONCE_INIT;
void OPENSSL_init_cpuid(void) { CRYPTO_once(&once, OPENSSL_cpuid_setup); }

#endif
