#ifndef __EFIRESET_REASON_H__
#define __EFIRESET_REASON_H__

#include "types.h"

typedef struct EfiResetReasonProtocol EfiResetReasonProtocol;

struct EfiResetReasonProtocol {
  uint64_t revision;
  EfiStatus (*get_reason)(EfiResetReasonProtocol* self, uint32_t* reason,
                          char16_t* reason_string, uint32_t* reason_len);
  EfiStatus (*clear_reason)(EfiResetReasonProtocol* self);
};

#endif /* __EFIRESET_REASON_H__ */