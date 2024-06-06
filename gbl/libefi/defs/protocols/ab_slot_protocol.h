/*
 * Copyright (C) 2024 The Android Open Source Project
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
 *
 */

#ifndef __AB_SLOT_PROTOCOL_H__
#define __AB_SLOT_PROTOCOL_H__

#include "system_table.h"
#include "types.h"

typedef enum EfiUnbootableReason {
  UnknownReason = 0,
  NoMoreTries,
  SystemUpdate,
  UserRequested,
  VerificationFailure,
} EfiUnbootableReason;

typedef enum EfiBootReason {
  EmptyEfiBootReason = 0,
  UnknownEfiBootReason = 1,
  Watchdog = 14,
  KernelPanic = 15,
  Recovery = 3,
  Bootloader = 55,
  Cold = 56,
  Hard = 57,
  Warm = 58,
  Shutdown,  // TODO: not sure what correct value is
  Reboot = 18,
} EfiBootReason;

typedef struct EfiGblSlotInfo {
  // One UTF-8 encoded single character
  uint32_t suffix;
  uint8_t priority;
  uint8_t tries;
  // True if slot has successfully booted
  bool successful;
  EfiUnbootableReason unbootable_reason;
  uint8_t merge_status;
} EfiGblSlotInfo;

typedef struct EfiGblSlotMetadataBlock {
  // True if persistent metadata tracks slot unbootable reasons.
  bool unbootable_metadata;
  uint8_t max_retries;
  EfiBootReason boot_reason;
  uint8_t slot_count;
} EfiGblSlotMetadataBlock;

typedef struct EfiGblSlotProtocol {
  // Currently must contain 1
  uint8_t revision;
  // Slot metadata query methods
  EfiStatus (*load_boot_data)(struct EfiGblSlotProtocol*,
                              EfiGblSlotMetadataBlock* /* out param*/);
  EfiStatus (*get_slot_info)(struct EfiGblSlotProtocol*, uint8_t,
                             EfiGblSlotInfo* /* out param */);
  EfiStatus (*get_current_slot)(struct EfiGblSlotProtocol*,
                                EfiGblSlotInfo* /* out param */);
  // Slot metadata manipulation methods
  EfiStatus (*set_active_slot)(struct EfiGblSlotProtocol*, uint8_t);
  EfiStatus (*set_slot_unbootable)(struct EfiGblSlotProtocol*, uint8_t,
                                   EfiUnbootableReason);
  EfiStatus (*mark_boot_attempt)(struct EfiGblSlotProtocol*);
  EfiStatus (*reinitialize)(struct EfiGblSlotProtocol*);
  // Miscellaneous methods
  EfiStatus (*get_boot_reason)(struct EfiGblSlotProtocol*,
                               EfiBootReason* /* out param */,
                               size_t* /* in-out param */,
                               uint8_t* /* out param*/);
  EfiStatus (*set_boot_reason)(struct EfiGblSlotProtocol*, EfiBootReason,
                               size_t, uint8_t*);
  EfiStatus (*flush)(struct EfiGblSlotProtocol*);
} EfiGblSlotProtocol;

#endif
