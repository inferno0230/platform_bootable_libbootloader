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

// This is a custom protocol introduced by GBL.
// See gbl/docs/gbl_efi_os_configuration_protocol.md for details.

#ifndef __GBL_OS_CONFIGURATION_PROTOCOL_H__
#define __GBL_OS_CONFIGURATION_PROTOCOL_H__

#include "types.h"

typedef enum GBL_DEVICE_TREE_SOURCE {
  VENDOR_BOOT,
  DTBO,
  DTB
} GblDeviceTreeSource;

typedef struct {
  // GblDeviceTreeSource
  uint32_t source;
  // values are zeroed and must not be used in case of VENDOR_BOOT source
  uint32_t id;
  uint32_t rev;
  uint32_t custom[4];
} GblDeviceTreeMetadata;

typedef struct {
  GblDeviceTreeMetadata metadata;
  // device tree/overlay buffer, cannot be null, guarantied to be 8-bytes
  // aligned
  const void* device_tree;
  size_t device_tree_bytes;
  // null by default, expected to set to the fdt header within provided
  // device_tree buffer in case it expected to be picked by GBL. Remain NULL if
  // not contribute to the final device tree.
  void* chosen;
} GblVerifiedDeviceTree;

// Warning: API is UNSTABLE
typedef struct GblEfiOsConfigurationProtocol {
  uint64_t revision;

  /**
   * Inspects a kernel command line built by GBL and generates fixup to apply.
   *
   * @param self Pointer to the EFI_GBL_OS_CONFIGURATION_PROTOCOL instance.
   * @param[in] command_line Pointer to the kernel command line built by GBL.
   * Expected to be null-terminated.
   * @param[out] fixup Pointer to a pre-allocated buffer to store the generated
   * command line fixup. GBL verifies and appends provided data into the final
   * command line. GBL expects a null-terminated kernel command line. Keep it
   * an empty string in case no fixup needs to be applied. GBL fails to boot in
   * case incorrect command line format is provided.
   * @param[in,out] fixup_buffer_size On input, pointer to the size of the
   * allocated fixup buffer. Expected to be updated by FW in case
   * EFI_BUFFER_TOO_SMALL occurred.
   *
   * @retval EFI_SUCCESS Kernel command line successfully fixed up.
   * @retval EFI_BUFFER_TOO_SMALL The `fixup` buffer is too small to hold the
   * command line fixup. `fixup_buffer_size` is updated with the required size.
   */
  EfiStatus (*fixup_kernel_commandline)(
      struct GblEfiOsConfigurationProtocol* self, const char8_t* command_line,
      char8_t* fixup, size_t* fixup_buffer_size);

  /**
   * Inspects a bootconfig built by GBL and generates fixup to apply.
   *
   * @param self Pointer to the EFI_GBL_OS_CONFIGURATION_PROTOCOL instance.
   * @param[in] bootconfig Pointer to the bootconfig built by GBL. Without
   * trailing.
   * @param[in] size Size of the bootconfig built by GBL. Without trailing.
   * @param[out] fixup Pointer to a pre-allocated buffer to store the generated
   * bootconfig fixup. GBL verifies and appends provided data into the final
   * bootconfig. Bootconfig trailer is optional. Keep it empty in case no fixup
   * needs to be applied. GBL fails to boot in case incorrect bootconfig format
   * is provided.
   * @param[in,out] fixup_buffer_size On input, pointer to the size of the
   * allocated fixup buffer. On output, updated with the size of the fixup data
   * written or required in case of EFI_BUFFER_TOO_SMALL.
   *
   * @retval EFI_SUCCESS Boot configuration successfully fixed up.
   * @retval EFI_BUFFER_TOO_SMALL The `fixup` buffer is too small to hold the
   * bootconfig fixup. `fixup_buffer_size` is updated with the required size.
   */
  EfiStatus (*fixup_bootconfig)(struct GblEfiOsConfigurationProtocol* self,
                                const char8_t* bootconfig, size_t size,
                                char8_t* fixup, size_t* fixup_buffer_size);

  /**
   * Inspects device trees and overlays loaded by GBL to determine which ones to
   * use.
   *
   * @param self Pointer to the EFI_GBL_OS_CONFIGURATION_PROTOCOL instance.
   * @param[in,out] device_trees Pointer to array of base device trees to select
   * from. Refer to `GblVerifiedDeviceTree.chosen` on how to select.
   * @param[in] num_device_trees The number of base device trees in the
   * `device_trees` array.
   * @param[in,out] overlays Pointer to array of overlays to select from. Refer
   * to `GblVerifiedDeviceTree.chosen` on how to select.
   * @param[in] num_overlays The number of overlays in the `overlays` array.
   *
   * @retval EFI_SUCCESS Base device trees and overlays inspected and selected.
   */
  EfiStatus (*build_device_tree)(struct GblEfiOsConfigurationProtocol* self,
                                 GblVerifiedDeviceTree* device_trees,
                                 size_t num_device_trees,
                                 GblVerifiedDeviceTree* overlays,
                                 size_t num_overlays);

  /**
   * Inspect the final device tree and apply required fixups.
   *
   * @param self Pointer to the EFI_GBL_OS_CONFIGURATION_PROTOCOL instance.
   * @param[in,out] device_tree Pointer to the device tree built by GBL.
   * @param[in,out] device_tree_buffer_size On input, pointer to the size of the
   * provided device tree buffer. Expected to be updated by FW in case
   * EFI_BUFFER_TOO_SMALL occurred.
   *
   * @retval EFI_SUCCESS Fixup actions successfully provided.
   * @retval EFI_BUFFER_TOO_SMALL The pre-allocated `device_tree` buffer is too
   * small to hold the necessary fixups. `device_tree_buffer_size` is updated
   * to the required size.
   */
  EfiStatus (*fixup_device_tree)(struct GblEfiOsConfigurationProtocol* self,
                                 void* device_tree,
                                 size_t* device_tree_buffer_size);
} GblEfiOsConfigurationProtocol;

#endif  //__GBL_OS_CONFIGURATION_PROTOCOL_H__
