#ifndef __EFI_RAM_PARTITION_H__
#define __EFI_RAM_PARTITION_H__

#include "types.h"

typedef struct EfiRamPartitionProtocol EfiRamPartitionProtocol;

typedef struct {
  uint64_t base;
  uint64_t available_length;
} RamPartitionEntry;

#define MAX_NAME_SZ 32

typedef struct {
  char name[MAX_NAME_SZ];
  uint64_t base;
  uint64_t size;
} PreLoadedImageEntry;

struct EfiRamPartitionProtocol {
  uint64_t revision;
  EfiStatus (*get_ram_partition_version)(EfiRamPartitionProtocol* self,
                                         uint32_t* major_version,
                                         uint32_t* minor_version);
  EfiStatus (*get_highest_bank_bit)(EfiRamPartitionProtocol* self,
                                    uint32_t* highest_bank_bit);
  EfiStatus (*get_ram_partitions)(EfiRamPartitionProtocol* self,
                                  RamPartitionEntry* ram_partitions,
                                  uint32_t* num_partition);
  EfiStatus (*get_min_pasr_size)(EfiRamPartitionProtocol* self,
                                 uint32_t* min_pasr_size);
  EfiStatus (*get_preloaded_image_table)(
      EfiRamPartitionProtocol* self, PreLoadedImageEntry* preloaded_image_table,
      uint32_t* num_preloaded_img);
};

#endif /* __EFI_RAM_PARTITION_H__ */