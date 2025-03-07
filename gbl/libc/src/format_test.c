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

#include <limits.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>

#include "gbl/print.h"

#define ASSERT_EQ(expected, actual)                           \
  do {                                                        \
    if ((expected) != (actual)) {                             \
      printf("    Assertion failed: expected %ld, got %ld\n", \
             (long)(expected), (long)(actual));               \
      return -1;                                              \
    }                                                         \
  } while (0)

#define ASSERT_STR_EQ(expected, actual)                             \
  do {                                                              \
    if (strcmp((expected), (actual)) != 0) {                        \
      printf("    Assertion failed: expected \"%s\", got \"%s\"\n", \
             (expected), (actual));                                 \
      return -1;                                                    \
    }                                                               \
  } while (0)

#define TEST_CASE(name)                                            \
  static int test_##name(void);                                    \
  __attribute__((constructor)) static void register_##name(void) { \
    register_test(#name, test_##name);                             \
  }                                                                \
  static int test_##name(void)

typedef struct {
  const char *name;
  int (*func)(void);
} TestEntry;

#define MAX_TESTS 1000
static TestEntry test_list[MAX_TESTS];
static int test_count = 0;

void register_test(const char *name, int (*func)(void)) {
  if (test_count < MAX_TESTS) {
    test_list[test_count].name = name;
    test_list[test_count].func = func;
    test_count++;
  }
}

// Cannot be larger then `PRINT_BUFFER_SIZE` from format.c
#define MOCK_PRINT_BUFFER_SIZE 2048
static char print_buffer[MOCK_PRINT_BUFFER_SIZE];

void gbl_print_string(const char *s) {
  strncpy(print_buffer, s, MOCK_PRINT_BUFFER_SIZE);
}

void test_gbl_printf(const char *fmt, ...) {
  va_list args;
  va_start(args, fmt);
  gbl_printf(fmt, args);
  va_end(args);
}

TEST_CASE(printf_format_string) {
  test_gbl_printf("before %s after", "text");
  ASSERT_STR_EQ("before text after", print_buffer);
  return 0;
}

TEST_CASE(printf_format_int) {
  test_gbl_printf("before %d after", 100);
  ASSERT_STR_EQ("before 100 after", print_buffer);
  return 0;
}

TEST_CASE(printf_format_char) {
  test_gbl_printf("char value: %c", 'a');
  ASSERT_STR_EQ("char value: a", print_buffer);
  return 0;
}

TEST_CASE(printf_format_char_ascii_code) {
  test_gbl_printf("char value: %hhd", 'a');
  ASSERT_STR_EQ("char value: 97", print_buffer);
  return 0;
}

TEST_CASE(printf_format_unsigned) {
  test_gbl_printf("Unsigned value: %u", 123456789U);
  ASSERT_STR_EQ("Unsigned value: 123456789", print_buffer);
  return 0;
}

TEST_CASE(printf_format_octal) {
  test_gbl_printf("Octal value: %o", 0777);
  ASSERT_STR_EQ("Octal value: 777", print_buffer);
  return 0;
}

TEST_CASE(printf_format_hex) {
  test_gbl_printf("Hex value: %x", 0xabcdef);
  ASSERT_STR_EQ("Hex value: abcdef", print_buffer);
  return 0;
}

TEST_CASE(printf_format_empty_string) {
  test_gbl_printf("String: '%s'", "");
  ASSERT_STR_EQ("String: ''", print_buffer);
  return 0;
}

TEST_CASE(printf_format_multiple) {
  test_gbl_printf("Values: %d %u %x %s", -42, 42U, 0x42, "forty-two");
  ASSERT_STR_EQ("Values: -42 42 42 forty-two", print_buffer);
  return 0;
}

TEST_CASE(printf_format_long_long) {
  long long val = 1234567890123LL;
  test_gbl_printf("Long long: %lld", val);
  ASSERT_STR_EQ("Long long: 1234567890123", print_buffer);
  return 0;
}

TEST_CASE(printf_format_llong_min) {
  long long val = LLONG_MIN;
  test_gbl_printf("LLONG_MIN: %lld", val);
  char expected[64];
  snprintf(expected, sizeof(expected), "LLONG_MIN: %lld", val);
  ASSERT_STR_EQ(expected, print_buffer);
  return 0;
}

TEST_CASE(printf_format_ullong_max) {
  unsigned long long val = ULLONG_MAX;
  test_gbl_printf("ULLONG_MAX: %llu", val);
  char expected[64];
  snprintf(expected, sizeof(expected), "ULLONG_MAX: %llu", val);
  ASSERT_STR_EQ(expected, print_buffer);
  return 0;
}

TEST_CASE(printf_format_unknown_specifier) {
  test_gbl_printf("Unknown specifier: %q");
  ASSERT_STR_EQ("Unknown specifier: %q", print_buffer);
  return 0;
}

TEST_CASE(printf_percent) {
  test_gbl_printf("percent: %%");
  ASSERT_STR_EQ("percent: %", print_buffer);
  return 0;
}

TEST_CASE(printf_skip_width_zero_flag) {
  test_gbl_printf("before %08d after", 42);
  ASSERT_STR_EQ("before 42 after", print_buffer);
  return 0;
}

TEST_CASE(printf_skip_precision_int) {
  test_gbl_printf("before %.5d after", 2025);
  ASSERT_STR_EQ("before 2025 after", print_buffer);
  return 0;
}

TEST_CASE(printf_format_int_negative) {
  test_gbl_printf("before %d after", -100);
  ASSERT_STR_EQ("before -100 after", print_buffer);
  return 0;
}

TEST_CASE(printf_skip_complex_flags_int) {
  test_gbl_printf("before %-015.6d after", -999);
  ASSERT_STR_EQ("before -999 after", print_buffer);
  return 0;
}

TEST_CASE(printf_skip_dynamic_width) {
  test_gbl_printf("before %*d after", 77);
  ASSERT_STR_EQ("before 77 after", print_buffer);
  return 0;
}

TEST_CASE(printf_skip_dynamic_precision) {
  test_gbl_printf("before %.*d after", 123);
  ASSERT_STR_EQ("before 123 after", print_buffer);
  return 0;
}

TEST_CASE(printf_skip_flags_string) {
  test_gbl_printf("before %-+#5.8s after", "TestMe!");
  ASSERT_STR_EQ("before TestMe! after", print_buffer);
  return 0;
}

TEST_CASE(printf_skip_plus_flag) {
  test_gbl_printf("before %+d after", 100);
  ASSERT_STR_EQ("before 100 after", print_buffer);
  return 0;
}

TEST_CASE(printf_skip_space_flag) {
  test_gbl_printf("before % d after", 500);
  ASSERT_STR_EQ("before 500 after", print_buffer);
  return 0;
}

int main() {
  printf("Running %d tests...\n", test_count);
  int passed = 0;

  for (int i = 0; i < test_count; ++i) {
    printf("Running test: %s\n", test_list[i].name);
    if (!test_list[i].func()) {
      printf("Test %s: PASSED\n\n", test_list[i].name);
      passed++;
    } else {
      printf("Test %s: !!!FAILED!!!\n\n", test_list[i].name);
    }
  }
  printf("%d/%d tests passed.\n", passed, test_count);
  return (passed == test_count) ? 0 : 1;
}