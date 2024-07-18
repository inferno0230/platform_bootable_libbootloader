#ifndef __EFIVERIFIEDBOOT_H__
#define __EFIVERIFIEDBOOT_H__

#include "types.h"

#define MAX_PNAME_LENGTH 32

typedef enum DEVICE_STATE_OP {
  READ_CONFIG,
  WRITE_CONFIG,
  DEVICE_STATE_MAX = 0xFFFFFFFF
} vb_device_state_op_t;

typedef enum BOOT_STATE {
  GREEN,
  ORANGE,
  YELLOW,
  RED,
  BOOT_STATE_MAX = 0xFFFFFFFF
} boot_state_t;

typedef struct DEVICE_INFO {
  uint8_t is_unlocked;
  uint8_t is_unlock_critical;
} device_info_vb_t;

typedef struct EfiVerifiedBootProtocol EfiVerifiedBootProtocol;

struct EfiVerifiedBootProtocol {
  uint64_t Revision;
  EfiStatus (*VBRwDeviceState)(EfiVerifiedBootProtocol *self, vb_device_state_op_t op, uint8_t *buf, uint32_t buf_len);
  EfiStatus (*VBDeviceInit)(EfiVerifiedBootProtocol *self, device_info_vb_t *devinfo);
  EfiStatus (*VBSendRot)(EfiVerifiedBootProtocol *self);
  EfiStatus (*VBSendMilestone)(EfiVerifiedBootProtocol *self);
  EfiStatus (*VBVerifyImage)(EfiVerifiedBootProtocol *self, uint8_t pname[MAX_PNAME_LENGTH], uint8_t *img, uint32_t img_len, boot_state_t *bootstate);
  EfiStatus (*VBDeviceResetState)(EfiVerifiedBootProtocol *self);
  EfiStatus (*VBIsDeviceSecure)(EfiVerifiedBootProtocol *self, uint8_t *State);
  EfiStatus (*VBGetBootState)(EfiVerifiedBootProtocol *self, boot_state_t *bootstate);
  EfiStatus (*VBGetCertFingerPrint)(EfiVerifiedBootProtocol *self, uint8_t *buf, uint32_t buf_len, uint32_t *out_len);
  EfiStatus (*VBIsKeymasterEnabled)(EfiVerifiedBootProtocol *self, uint8_t *KeymasterEnabled);
};

#endif /* __EFIVERIFIEDBOOT_H__ */