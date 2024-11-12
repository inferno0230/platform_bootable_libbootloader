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

//! Gbl AVB state (version, color, etc).

use avb::{IoError, IoResult};
use core::{
    fmt::{Display, Formatter},
    str::{from_utf8, FromStr},
};

/// https://source.android.com/docs/security/features/verifiedboot/boot-flow#communicating-verified-boot-state-to-users
#[derive(Clone, Copy, PartialEq)]
pub enum BootStateColor {
    /// Success .
    Green,
    /// Success but custom key is used.
    Yellow,
    /// Device is unlocked.
    Orange,
    /// No valid os found.
    Red,
}

/// To use in bootconfig.
impl Display for BootStateColor {
    fn fmt(&self, f: &mut Formatter) -> core::fmt::Result {
        f.write_str(match self {
            BootStateColor::Green => "green",
            BootStateColor::Yellow => "yellow",
            BootStateColor::Orange => "orange",
            BootStateColor::Red => "red",
        })
    }
}

/// https://source.android.com/docs/core/architecture/bootloader/version-info-avb
#[derive(Debug, PartialEq)]
pub struct OsVersion(pub u32);

impl TryFrom<&[u8]> for OsVersion {
    type Error = IoError;

    /// Convert A[.B[.C]] into single version number with the following binary layout:
    /// [major: 12 bits | minor: 10 bits | patch: 10 bits]
    fn try_from(bytes: &[u8]) -> IoResult<Self> {
        let s = from_utf8(bytes).map_err(|_| IoError::NoSuchValue)?;
        let mut parts = s.split('.');

        let major = parts.next().and_then(|s| u32::from_str(s).ok()).ok_or(IoError::NoSuchValue)?;
        let minor = parts
            .next()
            .map(|s| u32::from_str(s))
            .transpose()
            .map_err(|_| IoError::NoSuchValue)?
            .unwrap_or(0);
        let patch = parts
            .next()
            .map(|s| u32::from_str(s))
            .transpose()
            .map_err(|_| IoError::NoSuchValue)?
            .unwrap_or(0);

        if parts.next().is_some() || major >= 4096 || minor >= 1024 || patch >= 1024 {
            return Err(IoError::NoSuchValue);
        }

        Ok(OsVersion((major << 20) | (minor << 10) | patch))
    }
}

/// https://source.android.com/docs/core/architecture/bootloader/version-info-avb
#[derive(Debug, PartialEq)]
pub struct SecurityPatch(pub u32);

impl TryFrom<&[u8]> for SecurityPatch {
    type Error = IoError;

    /// Convert YYYY-MM-DD into single version number with the following binary layout:
    /// [year: 23 bits | month: 4 bits | day: 5 bits]
    fn try_from(bytes: &[u8]) -> IoResult<Self> {
        let s = from_utf8(bytes).map_err(|_| IoError::NoSuchValue)?;
        let mut parts = s.split('-');

        let year = parts.next().and_then(|s| u32::from_str(s).ok()).ok_or(IoError::NoSuchValue)?;
        let month = parts.next().and_then(|s| u32::from_str(s).ok()).ok_or(IoError::NoSuchValue)?;
        let day = parts.next().and_then(|s| u32::from_str(s).ok()).ok_or(IoError::NoSuchValue)?;

        if parts.next().is_some() || month == 0 || month > 12 || day == 0 || day > 31 {
            return Err(IoError::NoSuchValue);
        }

        Ok(SecurityPatch((year << 9) | (month << 5) | day))
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn os_version_parse_full() {
        let expected_version = (12 << 20) | (2 << 10) | 1;
        assert_eq!(OsVersion::try_from("12.2.1".as_bytes()), Ok(OsVersion(expected_version)));
    }

    #[test]
    fn os_version_parse_only_major() {
        let expected_version = (12 << 20) | (0 << 10) | 0;
        assert_eq!(OsVersion::try_from("12".as_bytes()), Ok(OsVersion(expected_version)));
    }

    #[test]
    fn os_version_parse_major_and_minor() {
        let expected_version = (12 << 20) | (10 << 10) | 0;
        assert_eq!(OsVersion::try_from("12.10".as_bytes()), Ok(OsVersion(expected_version)));
    }

    #[test]
    fn os_version_parse_max_values() {
        let expected_version = (4095 << 20) | (1023 << 10) | 1023;
        assert_eq!(
            OsVersion::try_from("4095.1023.1023".as_bytes()),
            Ok(OsVersion(expected_version))
        );
    }

    #[test]
    fn os_version_parse_leading_zeros() {
        let expected_version = (12 << 20) | (2 << 10) | 1;
        assert_eq!(
            OsVersion::try_from("0012.0002.0001".as_bytes()),
            Ok(OsVersion(expected_version))
        );
    }

    #[test]
    fn os_version_parse_too_many_segments() {
        // Should fail because there are too many segments
        assert!(OsVersion::try_from("12.0.0.1".as_bytes()).is_err());
    }

    #[test]
    fn os_version_parse_wrong_order() {
        // Should fail due to incorrect format
        assert!(OsVersion::try_from("1201..".as_bytes()).is_err());
    }

    #[test]
    fn os_version_parse_exceed_major() {
        // Major version exceeds the maximum allowed value
        assert!(OsVersion::try_from("4096.0.0".as_bytes()).is_err());
    }

    #[test]
    fn os_version_parse_exceed_minor() {
        // Minor version exceeds the maximum allowed value
        assert!(OsVersion::try_from("0.1024.0".as_bytes()).is_err());
    }

    #[test]
    fn os_version_parse_exceed_patch() {
        // Patch version exceeds the maximum allowed value
        assert!(OsVersion::try_from("0.0.1024".as_bytes()).is_err());
    }

    #[test]
    fn os_version_parse_non_numeric() {
        // Non-numeric input should fail
        assert!(OsVersion::try_from("a.b.c".as_bytes()).is_err());
    }

    #[test]
    fn os_version_parse_empty_string() {
        // Empty input should fail
        assert!(OsVersion::try_from("".as_bytes()).is_err());
    }

    #[test]
    fn os_version_parse_negative_numbers() {
        // Negative numbers should fail
        assert!(OsVersion::try_from("-1.0.0".as_bytes()).is_err());
    }

    #[test]
    fn os_version_parse_with_spaces() {
        // Spaces in input should fail
        assert!(OsVersion::try_from("12 .2.1".as_bytes()).is_err());
    }

    #[test]
    fn os_version_parse_extra_dots() {
        // Extra dots should fail
        assert!(OsVersion::try_from("12..2.1".as_bytes()).is_err());
    }

    #[test]
    fn security_patch_parse_full_date() {
        let expected_version = (2021 << 9) | (9 << 5) | 15;
        assert_eq!(
            SecurityPatch::try_from("2021-09-15".as_bytes()),
            Ok(SecurityPatch(expected_version))
        );
    }

    #[test]
    fn security_patch_parse_leading_zeros() {
        let expected_version = (2021 << 9) | (9 << 5) | 5;
        assert_eq!(
            SecurityPatch::try_from("2021-09-05".as_bytes()),
            Ok(SecurityPatch(expected_version))
        );
    }

    #[test]
    fn security_patch_parse_max_values() {
        let max_year = (1 << 23) - 1; // 8388607
        let expected_version = (max_year << 9) | (12 << 5) | 31;
        assert_eq!(
            SecurityPatch::try_from(format!("{}-12-31", max_year).as_bytes()),
            Ok(SecurityPatch(expected_version))
        );
    }

    #[test]
    fn security_patch_parse_too_many_segments() {
        // Should fail because there are too many segments
        assert!(SecurityPatch::try_from("2021-09-15-01".as_bytes()).is_err());
    }

    #[test]
    fn security_patch_parse_missing_parts() {
        // Should fail because parts are missing
        assert!(SecurityPatch::try_from("2021-09".as_bytes()).is_err());
        assert!(SecurityPatch::try_from("2021".as_bytes()).is_err());
    }

    #[test]
    fn security_patch_parse_invalid_month() {
        // Month is zero
        assert!(SecurityPatch::try_from("2021-00-15".as_bytes()).is_err());
        // Month exceeds maximum value
        assert!(SecurityPatch::try_from("2021-13-15".as_bytes()).is_err());
    }

    #[test]
    fn security_patch_parse_invalid_day() {
        // Day is zero
        assert!(SecurityPatch::try_from("2021-09-00".as_bytes()).is_err());
        // Day exceeds maximum value
        assert!(SecurityPatch::try_from("2021-09-32".as_bytes()).is_err());
    }

    #[test]
    fn security_patch_parse_non_numeric() {
        // Non-numeric input should fail
        assert!(SecurityPatch::try_from("year-month-day".as_bytes()).is_err());
    }

    #[test]
    fn security_patch_parse_empty_string() {
        // Empty input should fail
        assert!(SecurityPatch::try_from("".as_bytes()).is_err());
    }

    #[test]
    fn security_patch_parse_negative_numbers() {
        // Negative numbers should fail
        assert!(SecurityPatch::try_from("-2021-09-15".as_bytes()).is_err());
    }

    #[test]
    fn security_patch_parse_with_spaces() {
        // Spaces in input should fail
        assert!(SecurityPatch::try_from("2021 -09-15".as_bytes()).is_err());
    }

    #[test]
    fn security_patch_parse_extra_dashes() {
        // Extra dashes should fail
        assert!(SecurityPatch::try_from("2021--09-15".as_bytes()).is_err());
    }

    #[test]
    fn security_patch_parse_invalid_format() {
        // Incorrect date format
        assert!(SecurityPatch::try_from("2021/09/15".as_bytes()).is_err());
    }

    #[test]
    fn security_patch_parse_month_with_more_than_two_digits() {
        // Month with more than two digits
        assert!(SecurityPatch::try_from("2021-123-15".as_bytes()).is_err());
    }

    #[test]
    fn security_patch_parse_day_with_more_than_two_digits() {
        // Day with more than two digits
        assert!(SecurityPatch::try_from("2021-09-150".as_bytes()).is_err());
    }
}
