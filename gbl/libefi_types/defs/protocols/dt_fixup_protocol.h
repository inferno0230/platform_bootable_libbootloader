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

// This is a protocol proposed by U-boot and being used by Kernel UEFI stub.
// https://github.com/U-Boot-EFI/EFI_DT_FIXUP_PROTOCOL

#ifndef __EFI_DT_FIXUP_PROTOCOL_H__
#define __EFI_DT_FIXUP_PROTOCOL_H__

#include "types.h"

const uint64_t EFI_DT_FIXUP_PROTOCOL_REVISION = 0x00010000;

typedef struct EfiDtFixupProtocol {
  uint64_t revision;
  EfiStatus (*fixup)(struct EfiDtFixupProtocol* self, void* fdt,
                     size_t* buffer_size, uint32_t flags);
} EfiDtFixupProtocol;

#endif  // __EFI_DT_FIXUP_PROTOCOL_H__