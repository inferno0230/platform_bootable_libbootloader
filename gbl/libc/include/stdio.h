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

#ifndef __STDLIB_STDIO_H__
#define __STDLIB_STDIO_H__

#include <stdarg.h>
#include <stddef.h>

#define EOF (-1)
#define stderr NULL

typedef int FILE;
typedef char char_type;

int snprintf(char *s, size_t n, const char *fmt, ...);
int vsnprintf(char *s, size_t n, const char *format, va_list arg);
int sscanf(const char *s, const char *format, ...);
int fputs(const char *str, FILE *stream);
char *strerror(int errnum);
void perror(const char *s);

extern int errno;

#endif  // __STDLIB_STDIO_H__
