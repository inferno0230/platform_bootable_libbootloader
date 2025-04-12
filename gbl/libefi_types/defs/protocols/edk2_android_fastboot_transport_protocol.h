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

// This is a protocol proposed by EDK2.
// https://github.com/tianocore/edk2/blob/master/EmbeddedPkg/Include/Protocol/AndroidFastbootTransport.h


#ifndef __EDK2_ANDROID_FASTBOOT_TRANSPORT_H__
#define __EDK2_ANDROID_FASTBOOT_TRANSPORT_H__

#include "types.h"

typedef struct EfiEdk2AndroidFastbootTransportProtocol {
  EfiStatus (*start)(EfiEvent recevie_event);
  EfiStatus (*stop)(void);
  EfiStatus (*send)(size_t buffer_size, const void* buffer, EfiEvent * fatal_error_event);
  EfiStatus (*receive)(size_t* buffer_size, void** buffer);
} EfiEdk2AndroidFastbootTransportProtocol;

#endif // __EDK2_ANDROID_FASTBOOT_TRANSPORT_H__
