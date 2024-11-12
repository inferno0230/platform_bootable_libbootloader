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
 */

// This is a custom protocol introduced by GBL.
// See gbl/docs/gbl_efi_avb_protocol.md for details.

#ifndef __GBL_AVB_PROTOCOL_H__
#define __GBL_AVB_PROTOCOL_H__

#include "types.h"

// Os boot state color.
//
// https://source.android.com/docs/security/features/verifiedboot/boot-flow#communicating-verified-boot-state-to-users
typedef enum GBL_EFI_AVB_BOOT_STATE_COLOR {
  GREEN,
  YELLOW,
  ORANGE,
  RED
} GblEfiAvbBootStateColor;

// Os versions and secure_patches for different boot components. 0 values is
// used in case version / security patch isn't presented.
//
// version binary layout:
// major: 12 bits | minor: 10 bits | patch: 10 bits
//
// security patch binary layout:
// year: 23 bits | month: 4 bits | day: 5 bits
//
// https://source.android.com/docs/core/architecture/bootloader/version-info-avb
typedef struct {
  uint32_t boot_version;
  uint32_t boot_security_patch;
  uint32_t system_version;
  uint32_t system_security_patch;
  uint32_t vendor_version;
  uint32_t vendor_security_patch;
  // GblEfiAvbBootStateColor
  uint32_t color;
  // To extend state in the future.
  uint32_t reserved[12];
} GblEfiAvbDeviceState;

typedef struct GblEfiAvbProtocol {
  uint64_t revision;

  EfiStatus (*initialize)(struct GblEfiAvbProtocol* self, void** user_data);
  // https://source.android.com/docs/security/features/verifiedboot/boot-flow#locked-devices-with-custom-root-of-trust
  EfiStatus (*read_is_custom_key_used)(struct GblEfiAvbProtocol* self,
                                       void* user_data, bool* custom_key_used);
  EfiStatus (*set_device_state)(struct GblEfiAvbProtocol* self, void* user_data,
                                const GblEfiAvbDeviceState* state);
  EfiStatus (*uninitialize)(struct GblEfiAvbProtocol* self, void* user_data);

} GblEfiAvbProtocol;

#endif  //__GBL_AVB_PROTOCOL_H__
