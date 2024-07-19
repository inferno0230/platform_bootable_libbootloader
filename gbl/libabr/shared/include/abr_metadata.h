// Copyright 2024, The Android Open Source Project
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

#ifndef _LIBABR_SHARED_FORMAT_H_
#define _LIBABR_SHARED_FORMAT_H_

#ifdef __cplusplus
extern "C" {
#endif

#define ABR_MAGIC "\0AB0"
// A/B/R numeric slot index.
const unsigned int ABR_SLOT_A = 0;
const unsigned int ABR_SLOT_B = 1;
const unsigned int ABR_SLOT_R = 2;
// Oneshot recovery flag
const unsigned char ABR_ONESHOT_RECOVERY_FLAG = (1 << 0);

/* Struct used for recording per-slot metadata. */

typedef struct AbrSlotData {
  /* Slot priority. */
  unsigned char priority;
  /* Number of times left attempting to boot this slot */
  unsigned char tries_remaining;
  /* Non-zero if this slot has booted successfully. */
  unsigned char successful_boot;
  unsigned char reserved;
} __attribute__((packed)) AbrSlotData;

/* Struct used for recording A/B/R metadata.
 *
 * When serialized, data is stored in network byte-order.
 */
typedef struct AbrData {
  /* Magic number used for identification - see kAbrMagic. */
  unsigned char magic[4];
  /* Version of on-disk struct. */
  unsigned char version_major;
  unsigned char version_minor;
  /* Reserved for future use. */
  unsigned char reserved[2];
  /* A/B per-slot metadata. Recovery boot does not have its own data and will be
   * used if both A/B slots are not bootable.
   */
  AbrSlotData slot_data[2];
  /* One-shot flags */
  unsigned char one_shot_flags;
  /* Reserved for future use. */
  unsigned char reserved2[11];
  /* CRC32 of all 28 bytes preceding this field. */
  unsigned char crc32_be_bytes[4];
} __attribute__((packed)) AbrData;

/**
 * get_active_gbl_slot() - Gets the active GBL slot to boot according to A/B/R
 * metadata.
 *
 * @abr_data:	An instance of `AbrData` read from the `durable_boot` partition.
 * Returns: Numerical slot index. 0: _a slot, 1: _b slot, 2: _r slot.
 */
unsigned int get_active_gbl_slot(const AbrData abr_data);

#ifdef __cplusplus
}
#endif

#endif  // _LIBABR_SHARED_FORMAT_H_
