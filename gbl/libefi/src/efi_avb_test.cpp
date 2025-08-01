/*
 * Copyright (C) 2025 The Android Open Source Project
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

/*
 * Copyright (C) 2023 The Android Open Source Project
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */
#include <bindgen_unified_header.h>
#include <efi_sha_c.h>
#include <gtest/gtest.h>
#include <openssl/sha2.h>

#include <string_view>

template <size_t DIGEST_SIZE>
class EfiShaTraces {
 public:
  explicit EfiShaTraces(void* h)
      : hasher(h),
        init_call_count(0),
        update_call_count(0),
        final_call_count(0),
        digest{} {}

  EfiShaTraces() : EfiShaTraces(nullptr) {}
  EfiShaTraces(EfiShaTraces&&) = default;
  EfiShaTraces(EfiShaTraces const&) = default;

  EfiShaTraces& operator=(EfiShaTraces const&) = default;
  EfiShaTraces& operator=(EfiShaTraces&&) = default;

  void* hasher;
  uint32_t init_call_count;

  uint32_t update_call_count;

  uint32_t final_call_count;
  uint8_t digest[DIGEST_SIZE];
};

constexpr std::string_view MESSAGE =
    "Well if it seems to be real, it's illusion";

thread_local EfiShaTraces<AVB_SHA256_DIGEST_SIZE> sha256_traces;

extern "C" {
void* efi_sha256_init() {
  sha256_traces.init_call_count++;
  return sha256_traces.hasher;
}

void efi_sha256_update(void* hasher, uint8_t const* data, size_t len) {
  sha256_traces.update_call_count++;
}

void efi_sha256_final(void** hasher, uint8_t out[AVB_SHA256_DIGEST_SIZE]) {
  sha256_traces.final_call_count++;
  *out = *sha256_traces.digest;
}
}

TEST(EfiShaTest, Sha256Ssl) {
  AvbSHA256Ctx ctx;
  sha256_traces = EfiShaTraces<AVB_SHA256_DIGEST_SIZE>();
  avb_sha256_init(&ctx);
  avb_sha256_update(&ctx, reinterpret_cast<const uint8_t*>(MESSAGE.data()),
                    MESSAGE.size());
  uint8_t* digest = avb_sha256_final(&ctx);
  ASSERT_EQ(digest, ctx.buf);

  ASSERT_EQ(sha256_traces.init_call_count, 0);
  ASSERT_EQ(sha256_traces.update_call_count, 0);
  ASSERT_EQ(sha256_traces.final_call_count, 0);

  uint8_t expected[AVB_SHA256_DIGEST_SIZE];
  std::ignore = SHA256(reinterpret_cast<const uint8_t*>(MESSAGE.data()),
                       MESSAGE.size(), expected);

  ASSERT_EQ(ctx.buf, expected);
}

TEST(EfiShaTest, Sha256Efi) {
  AvbSHA256Ctx ctx;
  sha256_traces =
      EfiShaTraces<AVB_SHA256_DIGEST_SIZE>(reinterpret_cast<void*>(0xDEADBEEF));

  avb_sha256_init(&ctx);
  avb_sha256_update(&ctx, reinterpret_cast<const uint8_t*>(MESSAGE.data()),
                    MESSAGE.size());
  std::ignore = avb_sha256_final(&ctx);

  ASSERT_EQ(sha256_traces.init_call_count, 1);
  ASSERT_EQ(sha256_traces.update_call_count, 1);
  ASSERT_EQ(sha256_traces.final_call_count, 1);
}

thread_local EfiShaTraces<AVB_SHA512_DIGEST_SIZE> sha512_traces;
extern "C" {
void* efi_sha512_init() {
  sha512_traces.init_call_count++;
  return sha512_traces.hasher;
}

void efi_sha512_update(void* hasher, uint8_t const* data, size_t len) {
  sha512_traces.update_call_count++;
}

void efi_sha512_final(void** hasher, uint8_t out[AVB_SHA512_DIGEST_SIZE]) {
  sha512_traces.final_call_count++;
  *out = *sha512_traces.digest;
}
}

TEST(EfiShaTest, Sha512Ssl) {
  AvbSHA512Ctx ctx;
  sha512_traces = EfiShaTraces<AVB_SHA512_DIGEST_SIZE>();
  avb_sha512_init(&ctx);
  avb_sha512_update(&ctx, reinterpret_cast<const uint8_t*>(MESSAGE.data()),
                    MESSAGE.size());
  uint8_t* digest = avb_sha512_final(&ctx);
  ASSERT_EQ(digest, ctx.buf);

  ASSERT_EQ(sha512_traces.init_call_count, 0);
  ASSERT_EQ(sha512_traces.update_call_count, 0);
  ASSERT_EQ(sha512_traces.final_call_count, 0);

  uint8_t expected[AVB_SHA512_DIGEST_SIZE];
  std::ignore = SHA512(reinterpret_cast<const uint8_t*>(MESSAGE.data()),
                       MESSAGE.size(), expected);

  ASSERT_EQ(ctx.buf, expected);
}

TEST(EfiShaTest, Sha512Efi) {
  AvbSHA512Ctx ctx;
  sha512_traces =
      EfiShaTraces<AVB_SHA512_DIGEST_SIZE>(reinterpret_cast<void*>(0xDEADBEEF));

  avb_sha512_init(&ctx);
  avb_sha512_update(&ctx, reinterpret_cast<const uint8_t*>(MESSAGE.data()),
                    MESSAGE.size());
  std::ignore = avb_sha512_final(&ctx);

  ASSERT_EQ(sha512_traces.init_call_count, 1);
  ASSERT_EQ(sha512_traces.update_call_count, 1);
  ASSERT_EQ(sha512_traces.final_call_count, 1);
}
