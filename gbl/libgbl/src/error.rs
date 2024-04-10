// Copyright 2023, The Android Open Source Project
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

//! Error types used in libgbl.

use avb::{DescriptorError, SlotVerifyError};
use core::ffi::{FromBytesUntilNulError, FromBytesWithNulError};
use core::fmt::{Debug, Display, Formatter};
use gbl_storage::StorageError;

/// Helper type GBL functions will return.
pub type Result<T> = core::result::Result<T, IntegrationError>;

#[derive(Debug, PartialEq)]
/// Errors originating from GBL native logic.
pub enum Error {
    ArithmeticOverflow,
    /// Fail to hand off to kernel.
    BootFailed,
    /// Generic error
    Error,
    /// Error from GblOps implementation.
    GblOpsError,
    /// Missing all images required to boot system
    MissingImage,
    /// Functionality is not implemented
    NotImplemented,
    /// Some combination of parameters and global state prohibits the operation
    OperationProhibited,
    /// Internal error
    Internal,
    /// AvbOps were already borrowed. This would happen on second `load_and_verify_image()` call
    /// unless `reuse()` is called before.
    AvbOpsBusy,
}

impl Display for Error {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::ArithmeticOverflow => write!(f, "Arithmetic Overflow"),
            Error::BootFailed => write!(f, "Failed to boot"),
            Error::Error => write!(f, "Generic error"),
            Error::GblOpsError => write!(f, "Error from GblOps"),
            Error::MissingImage => write!(f, "Missing image required to boot system"),
            Error::NotImplemented => write!(f, "Functionality is not implemented"),
            Error::OperationProhibited => write!(f, "Operation is prohibited"),
            Error::Internal => write!(f, "Internal error"),
            Error::AvbOpsBusy => write!(f, "AvbOps were already borrowed"),
        }
    }
}

/// A helper macro for declaring a composite enum type that simply wraps other types as
/// entries. It auto-generate `From<...>` implementation for each entry type and a `Display`
/// trait implementation. The type for each entry must be different from each other and
/// implement the Display trait. i.e.:
///
/// ```rust
///   composite_enum! {
///       pub enum MyEnum {
///           Usize(usize),
///           I64(i64),
///       }
///   }
/// ```
///
/// expands to
///
/// ```rust
///   pub enum MyEnum {
///       Usize(usize),
///       I64(i64),
///   }
///
///   impl From<usize> for MyEnum {
///       fn from(ent: usize) -> MyEnum {
///           MyEnum::Usize(ent)
///       }
///   }
///
///   impl From<i64> for MyEnum {
///       fn from(ent: i64) -> MyEnum {
///           MyEnum::I64(ent)
///       }
///   }
///
///   impl Display for $MyEnum {
///       fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
///           ...
///       }
///   }
/// ```
#[macro_export]
macro_rules! composite_enum {
    // Top level macro ent. Match enum declaration code and
    (
        $(#[$outer:meta])*
        $vis:vis enum $name:ident {
            $(
                $(#[$inner:ident $($args:tt)*])*
                $ent:ident($ent_t:ty)
            ),*
            $(,)*
        }
    ) => {
        // Copy over enum declaration as it is.
        $(#[$outer])*
        $vis enum $name {
            $(
                $(#[$inner $($args)*])*
                $ent($ent_t)
            ),*
        }

        // Generate `From<...>` implementation.
        composite_enum!{$name,  $($ent($ent_t)),*}

        // Generate `Display` trait implementation.
        impl Display for $name {
            fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
                composite_enum!{self, f, $name, $($ent($ent_t)),*}
                unreachable!();
            }
        }
    };
    // `From<>` implementation generation. Base case.
    ($name:ident, $ent:ident($ent_t:ty)) => {
        impl From<$ent_t> for $name {
            fn from(ent: $ent_t) -> $name {
                $name::$ent(ent)
            }
        }
    };
    // `From<>` implementation generation. Recursive case.
    ($name:ident, $ent:ident($ent_t:ty), $($next:ident($next_t:ty)),+) => {
        composite_enum!{$name, $ent($ent_t)}
        composite_enum!{$name, $($next($next_t)),*}
    };
    // `Display` implementation match case generation. Base case.
    ($var:ident, $f:ident, $name:ident, $ent:ident($ent_t:ty)) => {
        // The match case in rust macro rule doesn't allow expanding to a dangling "=>" symbol.
        // We are required to generate a whole match {} block. Thus we use a workaround to generate
        // `match {}` block for each entry type.
        match $var {
            $name::$ent(v) => return write!($f, "{}:{}", stringify!($ent), v),
            _ => {}
        };
    };
    // `Display` implementation match case generation. Recursive case.
    ($var:ident, $f:ident, $name:ident, $ent:ident($ent_t:ty), $($next:ident($next_t:ty)),+) => {
        composite_enum!{$var, $f, $name, $ent($ent_t)}
        composite_enum!{$var, $f, $name, $($next($next_t)),*}
    };
}

/// `AvbDescriptorError` wraps `DescriptorError` and implements the Display trait.
///
/// Remove once upstream `DescriptorError` has a Display trait implementation.
#[derive(Debug)]
pub struct AvbDescriptorError(DescriptorError);

impl Display for AvbDescriptorError {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        write!(f, "Failed to get descriptor from AvbMeta: {:?}", self.0)
    }
}

composite_enum! {
    /// Top level error type that integrates errors from various dependency libraries.
    #[derive(Debug)]
    pub enum IntegrationError {
        /// Failed to get descriptor from AvbMeta
        AvbDescriptorError(AvbDescriptorError),
        /// Avb slot verification failed.
        /// SlotVerifyError is used without verify data.
        AvbSlotVerifyError(SlotVerifyError<'static>),
        GblNativeError(Error),
        FromBytesUntilNulError(FromBytesUntilNulError),
        FromBytesWithNulError(FromBytesWithNulError),
        StorageError(StorageError),
    }
}

#[cfg(test)]
mod tests {
    use super::AvbDescriptorError;
    use crate::*;
    use avb::{DescriptorError, SlotVerifyError};

    extern crate avb_sysdeps;

    #[test]
    fn test_error_output_formats() {
        assert_eq!("Generic error", format!("{}", Error::Error));
        assert_eq!(
            format!("AvbSlotVerifyError:{}", SlotVerifyError::Io),
            format!("{}", IntegrationError::AvbSlotVerifyError(SlotVerifyError::Io))
        );
        let err = AvbDescriptorError(DescriptorError::InvalidValue);
        assert_eq!(
            format!("AvbDescriptorError:{}", err),
            format!("{}", IntegrationError::AvbDescriptorError(err))
        );
    }
}
