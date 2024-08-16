// Copyright 2024, The Android Open Source Project
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! This library provides implementation for strtoul libc functions family.

use core::ffi::{c_char, c_int, c_ulong, CStr};
use safemath::SafeNum;

/// unsigned long int strtoul(const char *s, char **endptr, int base);
///
/// # Safety
///
/// * `s` must be valid pointer to null terminated C string
/// * `endptr` must be a valid non-null pointer that is available for writing.
#[no_mangle]
pub unsafe extern "C" fn strtoul(
    s: *const c_char,
    endptr: *mut *const c_char,
    base: c_int,
) -> c_ulong {
    assert!(!s.is_null());
    assert!(!endptr.is_null());
    assert!(base == 10 || base == 16);

    // SAFETY: `endptr` is a non-null pointer that is available for writing.
    unsafe { *endptr = s };

    // SAFETY: `s` is a valid null terminated string
    let bytes = unsafe { CStr::from_ptr(s) }.to_bytes();

    // Skip leading whitespace
    let mut pos = 0;
    while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
        pos += 1;
    }
    // Check for '0x' or '0X' prefix if base is 16
    if base == 16
        && pos < bytes.len() - 1
        && bytes[pos] == b'0'
        && (bytes[pos + 1] == b'x' || bytes[pos + 1] == b'X')
    {
        pos += 2;
    }

    let mut result: SafeNum = 0.into();
    while pos < bytes.len() {
        let symbol = bytes[pos];
        let value = match symbol {
            b'0'..=b'9' => symbol - b'0',
            b'a'..=b'f' if base == 16 => symbol - b'a' + 10,
            b'A'..=b'F' if base == 16 => symbol - b'A' + 10,
            _ => break,
        };
        result = result * base + value;
        pos += 1;
    }

    // SAFETY: `endptr` is a non-null pointer that is available for writing.
    unsafe { *endptr = s.add(pos) as *mut c_char };

    c_ulong::try_from(result).unwrap_or(c_ulong::MAX)
}

#[cfg(test)]
mod test {
    use super::*;
    use std::ffi::CString;
    use std::ptr::null_mut;

    fn to_cstr(s: &str) -> CString {
        CString::new(s).unwrap()
    }

    fn do_strtoul(input: &str, base: i32) -> (u64, Option<usize>) {
        let input_cstr = to_cstr(input);
        let mut end_ptr: *const c_char = null_mut();
        let result = unsafe { strtoul(input_cstr.as_ptr(), &mut end_ptr, base) };

        let end_position = if end_ptr.is_null() {
            None
        } else {
            let start_ptr = input_cstr.as_ptr();
            Some(unsafe { end_ptr.offset_from(start_ptr) } as usize)
        };

        (result, end_position)
    }

    // strtoul tests

    #[test]
    fn strtoul_basic_decimal() {
        let (r, end) = do_strtoul("12345", 10);
        assert_eq!(r, 12345);
        assert_eq!(end, Some(5));
    }

    #[test]
    fn strtoul_basic_hexadecimal() {
        let (r, end) = do_strtoul("1A3F", 16);
        assert_eq!(r, 0x1A3F);
        assert_eq!(end, Some(4));
    }

    #[test]
    fn strtoul_zero() {
        let (r, end) = do_strtoul("0", 10);
        assert_eq!(r, 0);
        assert_eq!(end, Some(1));
    }

    #[test]
    fn strtoul_empty_string() {
        let (r, end) = do_strtoul("", 10);
        assert_eq!(r, 0);
        // Empty input, end_ptr should point to the start
        assert_eq!(end, Some(0));
    }

    #[test]
    fn strtoul_invalid_characters() {
        let (r, end) = do_strtoul("123abc", 10);
        assert_eq!(r, 123);
        // Parsing stops at 'a', so end_ptr should point to index 3
        assert_eq!(end, Some(3));
    }

    #[test]
    fn strtoul_with_spaces() {
        let (r, end) = do_strtoul("   456", 10);
        assert_eq!(r, 456);
        assert_eq!(end, Some(6));
    }

    #[test]
    fn strtoul_hex_with_prefix() {
        let (r, end) = do_strtoul("0x1A3F", 16);
        assert_eq!(r, 0x1A3F);
        assert_eq!(end, Some(6));
    }

    #[test]
    fn strtoul_decimal_with_prefix() {
        let (r, end) = do_strtoul("0755", 10);
        assert_eq!(r, 755);
        assert_eq!(end, Some(4));
    }

    #[test]
    fn strtoul_overflow() {
        let (r, end) = do_strtoul("999999999999999999999999999999", 10);
        assert_eq!(r, c_ulong::MAX as u64);
        // Whole input string got processed, so end_ptr should point to the end
        assert_eq!(end, Some(30));
    }

    #[test]
    fn strtoul_underflow() {
        let (r, end) = do_strtoul("-1", 10);
        assert_eq!(r, 0);
        // No valid conversion, end_ptr should point to the start
        assert_eq!(end, Some(0));
    }
}
