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
 *
 */

#include <stddef.h>

#include "types.h"

#ifndef __IMAGE_LOADING_PROTOCOL_H__
#define __IMAGE_LOADING_PROTOCOL_H__

const uint64_t EFI_IMAGE_LOADING_PROTOCOL = 0x00010000;

const size_t GPT_PARTITIONS_MAX = 128;
const size_t GPT_NAME_LEN_U16 = 36;

typedef struct {
  char16_t ImageType[128];
  size_t SizeBytes;
} GblImageInfo;

typedef struct {
  EfiVirtualAddr* Memory;
  size_t SizeBytes;
} GblBuffer;

typedef struct EfiImageLoadingProtocol EfiImageLoadingProtocol;

struct EfiImageLoadingProtocol {
  uint64_t revision;
  EfiStatus (*get_buffer)(EfiImageLoadingProtocol* self, GblImageInfo ImageInfo,
                          GblBuffer Buffer);
  EfiStatus (*get_verify_partitions)(EfiImageLoadingProtocol* self,
                                     size_t NumberOfPartitions,
                                     char16_t Partitions[][GPT_NAME_LEN_U16]);
};

#endif  //__IMAGE_LOADING_PROTOCOL_H__
