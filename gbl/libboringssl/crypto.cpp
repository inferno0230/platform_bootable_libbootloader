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

// Note: we cannot use boringssl's "crypto/crypto.cc" to define OPENSSL_init_cpuid
//       et al. because it assumes more OS support than will be available in UEFI.
//       Just redefine the symbols we actually need and let the linker take care
//       of the rest.

#include <cstdlib>

#include <internal.h>

#ifdef NEED_CPUID
namespace bssl {

__attribute__((visibility("hidden"))) uint32_t OPENSSL_armcap_P = 0;

uint32_t OPENSSL_get_armcap(void) {
  OPENSSL_init_cpuid();
  return OPENSSL_armcap_P;
}

static CRYPTO_once_t once = CRYPTO_ONCE_INIT;

void OPENSSL_init_cpuid(void) { CRYPTO_once(&once, OPENSSL_cpuid_setup); }

}  // namespace bssl
#else
uint32_t OPENSSL_get_armcap(void) { return 0; }
#endif

// --- Entropy source (CRYPTO_sysrand) ---
//
// In UEFI there is no OS-provided entropy source. Instead, the EFI layer sets
// a function pointer at runtime (via GBL_set_sysrand_impl) that calls
// EFI_RNG_PROTOCOL to fill the buffer.

static void (*g_sysrand_impl)(uint8_t *buf, size_t len) = nullptr;

extern "C" void GBL_set_sysrand_impl(void (*impl)(uint8_t *, size_t)) {
  g_sysrand_impl = impl;
}

namespace bssl {

void CRYPTO_sysrand(uint8_t *buf, size_t len) {
  if (g_sysrand_impl == nullptr) {
    abort();
  }
  g_sysrand_impl(buf, len);
}

void CRYPTO_init_sysrand(void) {
  // No-op on UEFI: nothing to initialize.
}

uint64_t CRYPTO_get_fork_generation(void) {
  // UEFI does not fork; always return 0.
  return 0;
}

}  // namespace bssl

void RAND_need_entropy(size_t bytes_needed) {
  // Non-FIPS mode: this should not be called. If it is, the DRBG failed to
  // generate enough output, which means our entropy source is broken.
  abort();
}

namespace bssl {

int rand_fork_unsafe_buffering_enabled(void) {
  // UEFI does not fork; unsafe buffering is never enabled.
  return 0;
}

}  // namespace bssl

// --- Error queue stubs ---
//
// UEFI has no error queue. These are no-ops so BCM code that calls
// ERR_clear_error / ERR_peek_last_error can link.

extern "C" void ERR_clear_error(void) {
  // No-op: no error queue in UEFI.
}

extern "C" uint32_t ERR_peek_last_error(void) {
  // No-op: no error queue in UEFI, always return 0.
  return 0;
}
