#ifndef __EFI_CHIPINFO_H__
#define __EFI_CHIPINFO_H__

#include "types.h"

#define EFI_CHIPINFO_VERSION(major, minor) (((major) << 16) | (minor))
#define EFI_CHIPINFO_VERSION_UNKNOWN 0
#define EFICHIPINFO_MAX_ID_LENGTH 16
#define EFICHIPINFO_MAX_NAME_LENGTH 32
#define EFICHIPINFO_MAX_CPU_CLUSTERS 4
#define EFICHIPINFO_RAW_VERSION_UNKNOWN 0x0
#define EFICHIPINFO_RAW_ID_UNKNOWN 0x0
#define EFICHIPINFO_SERIAL_NUM_UNKNOWN 0x0
#define EFICHIPINFO_RAW_DEVICE_FAMILY_UNKNOWN 0x0
#define EFICHIPINFO_RAW_DEVICE_NUMBER_UNKNOWN 0x0
#define EFICHIPINFO_QFPROM_CHIPID_UNKNOWN 0x0

typedef uint32_t EFIChipInfoVersionType;
typedef uint32_t EFIChipInfoModemType;
typedef uint32_t EFIChipInfoSerialNumType;
typedef uint32_t EFIChipInfoQFPROMChipIdType;

typedef enum {
  EFICHIPINFO_ID_UNKNOWN = 0,
  EFICHIPINFO_ID_MSM8998 = 292,
  EFICHIPINFO_ID_APQ8098 = 319,
  EFICHIPINFO_ID_SDM845 = 321,
  EFICHIPINFO_NUM_IDS = 401,
  EFICHIPINFO_ID_32BITS = 0x7FFFFFFF
} EFI_CHIP_INFO_ID_TYPE;

typedef enum {
  EFICHIPINFO_FAMILY_UNKNOWN = 0,
  EFICHIPINFO_FAMILY_MSM8998 = 67,
  EFICHIPINFO_FAMILY_SDM845 = 79,
  EFICHIPINFO_NUM_FAMILIES = 102,
  EFICHIPINFO_FAMILY_32BITS = 0x7FFFFFFF
} EFI_CHIP_INFO_FAMILY_TYPE;

typedef enum {
  EFICHIPINFO_FOUNDRYID_UNKNOWN = 0,
  EFICHIPINFO_FOUNDRYID_TSMC = 1,
  EFICHIPINFO_FOUNDRYID_GF = 2,
  EFICHIPINFO_FOUNDRYID_SS = 3,
  EFICHIPINFO_FOUNDRYID_IBM = 4,
  EFICHIPINFO_FOUNDRYID_UMC = 5,
  EFICHIPINFO_FOUNDRYID_SMIC = 6,
  EFICHIPINFO_FOUNDRYID_SAMSUNG_S5 = 7,
  EFICHIPINFO_NUM_FOUNDRYIDS,
  EFICHIPINFO_FOUNDRYID_32BITS = 0x7FFFFFFF
} EFI_CHIP_INFO_FOUNDRY_ID_TYPE;

typedef enum {
  EFICHIPINFO_PART_UNKNOWN = 0,
  EFICHIPINFO_PART_GPU = 1,
  EFICHIPINFO_PART_VIDEO = 2,
  EFICHIPINFO_PART_CAMERA = 3,
  EFICHIPINFO_PART_DISPLAY = 4,
  EFICHIPINFO_PART_AUDIO = 5,
  EFICHIPINFO_PART_MODEM = 6,
  EFICHIPINFO_PART_WLAN = 7,
  EFICHIPINFO_PART_COMP = 8,
  EFICHIPINFO_PART_SENSORS = 9,
  EFICHIPINFO_PART_NPU = 10,
  EFICHIPINFO_PART_SPSS = 11,
  EFICHIPINFO_PART_NAV = 12,
  EFICHIPINFO_PART_COMPUTE_1 = 13,
  EFICHIPINFO_PART_DISPLAY_1 = 14,
  EFICHIPINFO_PART_NSP = 15,
  EFICHIPINFO_PART_EVA = 16,
  EFICHIPINFO_NUM_PARTS,
  EFICHIPINFO_PART_32BITS = 0x7FFFFFFF
} EFI_CHIP_INFO_PART_TYPE;

typedef enum {
  EFICHIPINFO_FEATURE_CODE_UNKNOWN = 0,
  EFICHIPINFO_FEATURE_CODE_AA = 0x01,
  EFICHIPINFO_FEATURE_CODE_AB = 0x02,
  EFICHIPINFO_FEATURE_CODE_AC = 0x03,
  EFICHIPINFO_FEATURE_CODE_AD = 0x04,
  EFICHIPINFO_FEATURE_CODE_AE = 0x05,
  EFICHIPINFO_FEATURE_CODE_AF = 0x06,
  EFICHIPINFO_FEATURE_CODE_AG = 0x07,
  EFICHIPINFO_FEATURE_CODE_AH = 0x08,
  EFICHIPINFO_FEATURE_CODE_Y0 = 0xf1,
  EFICHIPINFO_FEATURE_CODE_Y1 = 0xf2,
  EFICHIPINFO_FEATURE_CODE_Y2 = 0xf3,
  EFICHIPINFO_FEATURE_CODE_Y3 = 0xf4,
  EFICHIPINFO_FEATURE_CODE_Y4 = 0xf5,
  EFICHIPINFO_FEATURE_CODE_Y5 = 0xf6,
  EFICHIPINFO_FEATURE_CODE_Y6 = 0xf7,
  EFICHIPINFO_FEATURE_CODE_Y7 = 0xf8,
  EFICHIPINFO_FEATURE_CODE_Y8 = 0xf9,
  EFICHIPINFO_FEATURE_CODE_Y9 = 0xfa,
  EFICHIPINFO_FEATURE_CODE_YA = 0xfb,
  EFICHIPINFO_FEATURE_CODE_YB = 0xfc,
  EFICHIPINFO_FEATURE_CODE_YC = 0xfd,
  EFICHIPINFO_FEATURE_CODE_YD = 0xfe,
  EFICHIPINFO_FEATURE_CODE_YE = 0xff,
  EFICHIPINFO_FEATURE_CODE_YF = 0x100,
  EFICHIPINFO_FEATURE_CODE_32BITS = 0x7fffffff
} EFI_CHIP_INFO_FEATURE_CODE_TYPE;

typedef enum {
  EFICHIPINFO_P_CODE_UNKNOWN = 0,
  EFICHIPINFO_P_CODE_0 = 0x1,
  EFICHIPINFO_P_CODE_1 = 0x2,
  EFICHIPINFO_P_CODE_2 = 0x3,
  EFICHIPINFO_P_CODE_3 = 0x4,
  EFICHIPINFO_P_CODE_4 = 0x5,
  EFICHIPINFO_P_CODE_5 = 0x6,
  EFICHIPINFO_P_CODE_6 = 0x7,
  EFICHIPINFO_P_CODE_7 = 0x8,
  EFICHIPINFO_P_CODE_32BITS = 0x7fffffff
} EFI_CHIP_INFO_P_CODE_TYPE;

typedef struct {
  EFI_CHIP_INFO_FEATURE_CODE_TYPE feature_code;
  EFI_CHIP_INFO_P_CODE_TYPE p_code;
} EFI_CHIP_INFO_SKU_TYPE;

#define EFI_CHIPINFO_PROTOCOL_REVISION_3 0x0000000000010003
#define EFI_CHIPINFO_PROTOCOL_REVISION_4 0x0000000000010004
#define EFI_CHIPINFO_PROTOCOL_REVISION_5 0x0000000000010005
#define EFI_CHIPINFO_PROTOCOL_REVISION EFI_CHIPINFO_PROTOCOL_REVISION_5

typedef struct EfiChipInfoProtocol EfiChipInfoProtocol;

struct EfiChipInfoProtocol {
  uint64_t revision;
  EfiStatus (*get_chip_version)(EfiChipInfoProtocol* self,
                                EFIChipInfoVersionType* version);
  EfiStatus (*get_raw_chip_version)(EfiChipInfoProtocol* self,
                                    uint32_t* version);
  EfiStatus (*get_chip_id)(EfiChipInfoProtocol* self,
                           EFI_CHIP_INFO_ID_TYPE* id);
  EfiStatus (*get_raw_chip_id)(EfiChipInfoProtocol* self, uint32_t* id);
  EfiStatus (*get_chip_id_string)(EfiChipInfoProtocol* self, char* id_string,
                                  uint32_t max_length);
  EfiStatus (*get_chip_family)(EfiChipInfoProtocol* self,
                               EFI_CHIP_INFO_FAMILY_TYPE* family);
  EfiStatus (*get_modem_support)(EfiChipInfoProtocol* self,
                                 EFIChipInfoModemType* modem);
  EfiStatus (*get_processor_name_string)(EfiChipInfoProtocol* self,
                                         char* name_string,
                                         uint32_t max_length);
  EfiStatus (*get_serial_number)(EfiChipInfoProtocol* self,
                                 EFIChipInfoSerialNumType* serial_number);
  EfiStatus (*get_foundry_id)(EfiChipInfoProtocol* self,
                              EFI_CHIP_INFO_FOUNDRY_ID_TYPE* foundry_id);
  EfiStatus (*get_raw_device_family)(EfiChipInfoProtocol* self, uint32_t* id);
  EfiStatus (*get_raw_device_number)(EfiChipInfoProtocol* self, uint32_t* id);
  EfiStatus (*get_qfprom_chip_id)(EfiChipInfoProtocol* self,
                                  EFIChipInfoQFPROMChipIdType* qfprom_chip_id);
  EfiStatus (*get_marketing_name_string)(EfiChipInfoProtocol* self,
                                         char* name_string,
                                         uint32_t max_length);
  EfiStatus (*get_subset_part)(EfiChipInfoProtocol* self,
                               EFI_CHIP_INFO_PART_TYPE part, uint32_t* mask);
  EfiStatus (*get_subset_cpus)(EfiChipInfoProtocol* self, uint32_t cpu_cluster,
                               uint32_t* mask);
  EfiStatus (*get_sku)(EfiChipInfoProtocol* self,
                       EFI_CHIP_INFO_SKU_TYPE* sku_info);
  EfiStatus (*get_num_functional_clusters)(EfiChipInfoProtocol* self,
                                           uint32_t* num_clusters);
  EfiStatus (*get_boot_cluster_and_core)(EfiChipInfoProtocol* self,
                                         uint32_t* cluster, uint32_t* core);
  EfiStatus (*get_disabled_features)(EfiChipInfoProtocol* self,
                                     EFI_CHIP_INFO_PART_TYPE part, uint32_t idx,
                                     uint32_t* mask);
  EfiStatus (*is_part_disabled)(EfiChipInfoProtocol* self,
                                EFI_CHIP_INFO_PART_TYPE part, uint32_t idx,
                                bool* mask);
  EfiStatus (*get_disabled_cpus)(EfiChipInfoProtocol* self,
                                 uint32_t cpu_cluster, uint32_t* mask);
};

extern EfiGuid gEfiChipInfoProtocolGuid;

#endif /* __EFI_CHIPINFO_H__ */