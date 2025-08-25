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

use core::fmt::{Display, Formatter};
use liberror::Result;

/// https://source.android.com/docs/security/features/verifiedboot/boot-flow#communicating-verified-boot-state-to-users
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum BootStateColor {
    /// Success.
    Green,
    /// Success but custom key is used.
    Yellow,
    /// Device is unlocked.
    Orange,
    /// No valid OS found.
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

/// The verity mode value from AVB command line indicating "enforced".
const AVB_VERITY_MODE_ENFORCED: &str = "enforcing";
/// The verity mode value from AVB command line indicating "eio".
const AVB_VERITY_MODE_EIO: &str = "eio";
/// The verity mode value from AVB command line indicating "disabled".
const AVB_VERITY_MODE_DISABLED: &str = "disabled";

/// https://android.googlesource.com/platform/external/avb/+/android16-release/README.md#handling-dm_verity-errors
/// https://source.android.com/docs/security/features/verifiedboot/boot-flow#dm-verity-corruption
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HashTreeMode {
    /// Dm-verity is disabled.
    Enforced,
    /// Corruption is detected.
    EnforcedEio,
    /// Dm-verity is disabled via vbmeta header.
    Disabled,
}

impl TryFrom<&str> for HashTreeMode {
    type Error = liberror::Error;

    fn try_from(value: &str) -> Result<Self> {
        match value {
            AVB_VERITY_MODE_ENFORCED => Ok(Self::Enforced),
            AVB_VERITY_MODE_EIO => Ok(Self::EnforcedEio),
            AVB_VERITY_MODE_DISABLED => Ok(Self::Disabled),
            _ => Err(Self::Error::InvalidInput),
        }
    }
}

/// https://source.android.com/docs/security/features/verifiedboot/boot-flow#locked-devices-with-custom-root-of-trust
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum KeyValidationStatus {
    /// Vbmeta key is matched with a production key.
    Valid,
    /// Vbmeta key is matched with a custom key.
    ValidCustomKey,
    /// Vbmeta key isn't matched.
    Invalid,
}
