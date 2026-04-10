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

#include <stdlib.h>
#include <stddef.h>
#include <locale.h>
#include <nl_types.h>

void *bsearch(const void *key, const void *base, size_t nmemb, size_t size,
              int (*compar)(const void *, const void *)) {
    const char *base_ptr = (const char *)base;
    size_t l = 0;
    size_t u = nmemb;
    while (l < u) {
        size_t idx = l + (u - l) / 2;
        const void *p = base_ptr + idx * size;
        int res = compar(key, p);
        if (res < 0) {
            u = idx;
        } else if (res > 0) {
            l = idx + 1;
        } else {
            return (void *)p;
        }
    }
    return NULL;
}

void qsort(void *base, size_t nmemb, size_t size,
           int (*compar)(const void *, const void *)) {
    char *base_ptr = (char *)base;
    for (size_t i = 0; i < nmemb; i++) {
        for (size_t j = 0; j < nmemb - 1 - i; j++) {
            char *p1 = base_ptr + j * size;
            char *p2 = base_ptr + (j + 1) * size;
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

int errno = 0;


#ifdef __GBL_LIBC_STUBS__
char *setlocale(int category, const char *locale) {
    return NULL;
}

static struct lconv posix_lconv = {
    .decimal_point = ".",
    .thousands_sep = "",
    .grouping = "",
    .int_curr_symbol = "",
    .currency_symbol = "",
    .mon_decimal_point = "",
    .mon_thousands_sep = "",
    .mon_grouping = "",
    .positive_sign = "",
    .negative_sign = "",
};

struct lconv *localeconv(void) {
    return &posix_lconv;
}

double _strtod_l(const char* nptr, char** endptr, _locale_t loc) { return 0.0; }
long long _strtoi64_l(const char* nptr, char** endptr, int base, _locale_t loc) { return 0; }
unsigned long long _strtoui64_l(const char* nptr, char** endptr, int base, _locale_t loc) { return 0; }

locale_t uselocale(locale_t newloc) { return NULL; }

float strtof_l(const char *nptr, char **endptr, locale_t loc) { return 0.0f; }
double strtod_l(const char *nptr, char **endptr, locale_t loc) { return 0.0; }
long long strtoll_l(const char *nptr, char **endptr, int base, locale_t loc) { return 0; }
unsigned long long strtoull_l(const char *nptr, char **endptr, int base, locale_t loc) { return 0; }
long double strtold_l(const char *nptr, char **endptr, locale_t loc) { return 0.0L; }

nl_catd catopen(const char* name, int oflag) { return (nl_catd)-1; }
char* catgets(nl_catd catd, int set_id, int msg_id, const char* s) { return (char*)s; }
int catclose(nl_catd catd) { return -1; }

int getentropy(void *buffer, size_t length) { return -1; }
char *getenv(const char *name) { return NULL; }
#endif

#ifdef __GBL_LIBC_STUBS__
extern void *gbl_malloc(size_t request_size, size_t alignment);
extern void gbl_free(void *ptr, size_t alignment);
void *malloc(size_t size) { return gbl_malloc(size, 8); }
void free(void *ptr) { gbl_free(ptr, 8); }
void *realloc(void *ptr, size_t size) {
    if (!ptr) return malloc(size);
    if (!size) { free(ptr); return NULL; }
    extern void *memcpy(void *dest, const void *src, size_t n);
    size_t *s_ptr = (size_t*)ptr;
    size_t offset = s_ptr[-1];
    size_t total_size = s_ptr[-2];
    void *new_ptr = malloc(size);
    if (new_ptr) {
        size_t old_usable = total_size - offset;
        memcpy(new_ptr, ptr, size < old_usable ? size : old_usable);
        free(ptr);
    }
    return new_ptr;
}
#endif
