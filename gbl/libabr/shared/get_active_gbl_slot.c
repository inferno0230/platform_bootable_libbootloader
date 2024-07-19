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

// This file gives a reference API `get_active_slot()` that selects the active
// slot according the Fuchsia A/B/R protocol. For devices supporting slotted
// firmware i.e. gbl_a/gbl_b/gbl_r, the firmware should use the same logic in
// this file for selecting the GBL slot to boot. It is recommended that the
// loader reuse the code directly. The loader should read an instance of
// `AbrData` from the "durable_boot" partition (Fuchsia standard partition for
// A/B/R metadata) and passes it to `get_active_slot` to get the GBL slot to
// boot.

#include "abr_metadata.h"

static unsigned char is_slot_bootable(const struct AbrSlotData slot) {
  return (slot.priority > 0) &&
         (slot.successful_boot || (slot.tries_remaining > 0));
}

static unsigned char normalized_priority(const struct AbrSlotData slot) {
  return is_slot_bootable(slot) ? slot.priority : 0;
}

unsigned int get_active_gbl_slot(const struct AbrData abr_data) {
  // Note: We only validate as much as the magic and ignore CRC. This is OK as
  // GBL will do another check and re-initialize the metadata. If the selected
  // slot doesn't match the re-initialized one, GBL will trigger a reboot.
  // In practice, the most common cause of invalid metadata is erasing
  // partition, which can be detected by checking magic.
  for (unsigned char i = 0; i < sizeof(abr_data.magic); i++) {
    if (abr_data.magic[i] != ABR_MAGIC[i]) {
        // Invalid metadata. Returns A slot as it is the active slot after
        // re-initialization.
        return ABR_SLOT_A;
    }
  }
  unsigned char pri_a = normalized_priority(abr_data.slot_data[ABR_SLOT_A]);
  unsigned char pri_b = normalized_priority(abr_data.slot_data[ABR_SLOT_B]);
  if ((abr_data.one_shot_flags & ABR_ONESHOT_RECOVERY_FLAG) ||
      (!pri_a && !pri_b)) {
    return ABR_SLOT_R;
  }
  return pri_a > pri_b ? ABR_SLOT_A : ABR_SLOT_B;
}
