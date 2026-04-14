/*
 * Copyright (C) 2025 The Android Open Source Project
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
 */

#include <locale.h>
#include <nl_types.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>


int errno = 0;

void qsort(void* base, size_t nmemb, size_t size,
           int (*compar)(const void*, const void*)) {
  char* base_ptr = (char*)base;
  for (size_t i = 0; i < nmemb; i++) {
    for (size_t j = 0; j < nmemb - 1 - i; j++) {
      char* p1 = base_ptr + j * size;
      char* p2 = base_ptr + (j + 1) * size;
      if (compar(p1, p2) > 0) {
        // Swap
        for (size_t k = 0; k < size; k++) {
          char tmp = p1[k];
          p1[k] = p2[k];
          p2[k] = tmp;
        }
      }
    }
  }
}

#ifdef __GBL_LIBC_STUBS__

extern void* bsearch_rust(const void* key, const void* base, size_t nmemb, size_t size,
                          int (*compar)(const void*, const void*));

void* bsearch(const void* key, const void* base, size_t nmemb, size_t size,
              int (*compar)(const void*, const void*)) {
  return bsearch_rust(key, base, nmemb, size, compar);
}


extern void* gbl_malloc(size_t request_size, size_t alignment);
extern void gbl_free(void* ptr, size_t alignment);
extern void* gbl_realloc(void* ptr, size_t new_size, size_t alignment);

void* malloc(size_t size) { return gbl_malloc(size, 8); }
void free(void* ptr) { gbl_free(ptr, 8); }

void* realloc(void* ptr, size_t size) {
  return gbl_realloc(ptr, size, 8);
}

#endif  // __GBL_LIBC_STUBS__
