#ifndef __EFIQSEECOM_H__
#define __EFIQSEECOM_H__

#include "types.h"

typedef struct EfiQcomQseeProtocol EfiQcomQseeProtocol;

struct EfiQcomQseeProtocol {
  uint64_t revision;
  EfiStatus (*start_app)(EfiQcomQseeProtocol* self, const char8_t* app_name,
                         uint32_t* handle);
  EfiStatus (*shutdown_app)(EfiQcomQseeProtocol* self, uint32_t handle);
  EfiStatus (*send_cmd)(EfiQcomQseeProtocol* self, uint32_t handle,
                        uint8_t* send_buff, uint32_t sbuf_len, uint8_t* rsp_buf,
                        uint32_t rbuf_len);
  EfiStatus (*start_app_by_guid)(EfiQcomQseeProtocol* self, EfiGuid* app_name,
                                 uint32_t* handle);
};

#endif /* __EFIQSEECOM_H__ */
