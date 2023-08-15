// Copyright 2023 The Fuchsia Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.

#include <stddef.h>
#include <stdint.h>

// Following are native implementations of functions in <string.h> that are not
// provided by the toolchain for RISC-V targets. They are simply for getting
// compilation passed and not necessarily optimzied
extern "C" {

int memcmp(const void* s1, const void* s2, size_t count) {
  const uint8_t *left = static_cast<const uint8_t*>(s1);
  const uint8_t *right = static_cast<const uint8_t*>(s2);
  for (size_t i = 0; i < count; i++) {
    if (left[i] == right[i]) {
      continue;
    }
    return left[i] < right[i] ? -1 : 1;
  }
  return 0;
}

void* memmove(void* dest, void const* src, size_t count) {
  uint8_t* _dest = static_cast<uint8_t*>(dest);;
  const uint8_t* _src = static_cast<const uint8_t*>(src);
  if (dest < src) {
    for (size_t i = 0; i < count; i++) {
      _dest[i] = _src[i];
    }
  } else {
    for (size_t i = count; i > 0; i--) {
      _dest[i - 1] = _src[i - 1];
    }
  }
  return dest;
}

size_t strlen(const char* str) {
  size_t i = 0;
  for (; str[i] != 0; i++) {
  }
  return i;
}

void* memset(void* ptr, int value, size_t num) {
  uint8_t* start = static_cast<uint8_t*>(ptr);
  for (size_t i = 0; i < num; i++) {
    start[i] = value;
  }
  return ptr;
}

void* memcpy(void* dest, const void* src, size_t num) { return memmove(dest, src, num); }

}
