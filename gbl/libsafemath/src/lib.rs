// Copyright (C) 2024  Google LLC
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
//! # safemath library
//!
//! This library provides an API to safely work with unsigned integers. At a high level, all math
//! operations are checked by default rather than having to remember to call specific `checked_*`
//! functions, so that the burden is on the programmer if they want to perform unchecked math
//! rather than the other way around:
//!
//! ```
//! use safemath::SafeNum;
//!
//! let safe = SafeNum::from(0);
//! let result = safe - 1;
//! assert!(i32::try_from(result).is_err());
//!
//! let safe_chain = (SafeNum::from(BIG_NUMBER) * HUGE_NUMBER) / MAYBE_ZERO;
//! // If any operation would have caused an overflow or division by zero,
//! // the number is flagged and the lexical location is specified for logging.
//! if safe_chain.has_error() {
//!     eprintln!("safe_chain error = {:#?}", safe_chain);
//! }
//! ```
//!
//! In addition to checked-by-default arithmetic, the API exposed here support
//! more natural usage than the `checked_*` functions by allowing chaining
//! of operations without having to check the result at each step.
//! This is similar to how floating-point `NaN` works - you can continue to use the
//! value, but continued operations will just propagate `NaN`.
//!
//! ## Supported Operations
//!
//! ### Arithmetic
//! The basic arithmetic operations are supported:
//! addition, subtraction, multiplication, division, and remainder.
//! The right hand side may be another SafeNum or any integer,
//! and the result is always another SafeNum.
//! If the operation would result in an overflow or division by zero,
//! or if converting the right hand element to a `u64` would cause an error,
//! the result is an error-tagged SafeNum that tracks the lexical origin of the error.
//!
//! ### Comparison
//! SafeNums support comparison relations on other SafeNums (i.e. <, >, >=, <=, ==, !=)
//! with similar caveats to comparing floating point NaN.
//!
//! Warning: error-tagged SafeNums do NOT COMPARE TRUTHILY WITH OTHER NUMBERS!!!
//! ```
//! use itertools::Itertools;
//!
//! let overflow = SafeNum::MAX + 1;
//! let secondflow = SafeNum::MAX - 1 + 2;
//! let zerodiv = SafeNum::ZERO / 0;
//! let valid = SafeNum::from(16);
//! for (a, b) in [overflow, secondflow, zerodiv, valid].combinations(2) {
//!     assert!(!(a < b));
//!     assert!(!(a =< b));
//!     assert!(!(a > b));
//!     assert!(!(a >= b));
//!     assert_ne!(a, b);
//! }
//! assert_eq!(overflow, overflow);
//! assert_eq!(secondflow, secondflow);
//! assert_eq!(zerodiv, zerodiv);
//! ```
//!
//! ### Conversion from and to SafeNum
//! SafeNums support conversion to and from all integer types.
//! Conversion to SafeNum from signed integers and from usize and u128
//! can fail, generating an error value that is then propagated.
//! Conversion from SafeNum to all integers is only exposed via `try_from`
//! in order to force the user to handle potential resultant errors.
//!
//! There is also a conversion helper macro that makes it easier
//! to use intermediate results in locations that require regular integers
//! and may propagate their own error types.
//!
//! E.g.
//! ```
//! fn do_a_thing(a: SafeNum) -> Result<(), &'static str> {
//!     call_func(16, safemath::force_num!(a, u32, "`a` param was an error")?);
//!     Ok(())
//! }
//! ```
//!
//! ### Miscellaneous
//! SafeNums also provide helper methods to round up or down
//! to the nearest multiple of another number
//! and helper predicate methods that indicate whether the SafeNum
//! is valid or is tracking an error.
//!
//! Also provided are constants `SafeNum::MAX`, `SafeNum::MIN`, and `SafeNum::ZERO`.
//!
//! Warning: SafeNum can help prevent, isolate, and detect arithmetic overflow
//!          but it is not a panacea. Comparison operations in particular
//!          are easy to use incorrectly and need to be handled carefully.
//!          A safe alternative is to force conversion to `u64` at the point of
//!          comparison and handle any errors then and there.
//!
//!          E.g.
//!          ```
//!          fn my_compare(a: SafeNum, b: SafeNum) -> Result<bool, &'static str> {
//!              let a = safemath::force_num!(a, u64, "conversion error: a")?;
//!              let b = safemath::force_num!(b, u64, "conversion error: b")?;
//!              Ok(a < b)
//!          }
//!          ```
//!
//! Note:    SafeNum arithmetic is much slower than arithmetic on integer primitives.
//!          If you are concerned about performance, be sure to run benchmarks.
#![cfg_attr(not(test), no_std)]

extern crate core;

use core::convert::TryFrom;
use core::fmt;
use core::ops::{Add, AddAssign, Div, DivAssign, Mul, MulAssign, Rem, RemAssign, Sub, SubAssign};
use core::panic::Location;

pub type Error = &'static Location<'static>;

#[derive(Copy, Clone, PartialEq)]
pub struct SafeNum(Result<u64, Error>);

/// Helper macro to force conversion to a specific integer type
/// and propagate errors in a way surrounding code is expecting.
// TODO: try for something more sophisticated with type inference.
#[macro_export]
macro_rules! force_num {
    ($exp:expr, $into_type:tt, $err:expr $(, $err_inspector:expr)?) => {
        $into_type::try_from($exp)$(.inspect_err($err_inspector))?.or_else(|_| Err($err))
    };
}

impl fmt::Debug for SafeNum {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Ok(val) => write!(f, "val = {}", val),
            Err(location) => write!(f, "error at {}", location),
        }
    }
}

impl SafeNum {
    pub const MAX: SafeNum = SafeNum(Ok(u64::MAX));
    pub const MIN: SafeNum = SafeNum(Ok(u64::MIN));
    pub const ZERO: SafeNum = SafeNum(Ok(0));

    /// Round `self` down to the nearest multiple of `rhs`.
    #[track_caller]
    pub fn round_down<T>(self, rhs: T) -> Self
    where
        Self: Rem<T, Output = Self>,
    {
        self - (self % rhs)
    }

    /// Round `self` up to the nearest multiple of `rhs`.
    #[track_caller]
    pub fn round_up<T>(self, rhs: T) -> Self
    where
        Self: Add<T, Output = Self> + From<T>,
        T: From<u8> + Copy,
    {
        // TODO: rework the type constraints and expression
        // so that the types flow better.
        ((self + rhs) - 1u8.into()).round_down(rhs)
    }

    /// Returns whether self is the result of an operation that has errored.
    pub const fn has_error(&self) -> bool {
        self.0.is_err()
    }

    /// Returns whether self represents a valid, non-overflowed integer.
    pub const fn is_valid(&self) -> bool {
        self.0.is_ok()
    }
}

impl core::cmp::PartialOrd for SafeNum {
    /// Implement partial_cmp for SafeNum
    ///
    /// Note: Comparing SafeNums is useful but easy to get wrong.
    ///       The obvious alternative is to make SafeNum not comparable at all,
    ///       forcing users to convert to a real integer when comparing and
    ///       making them handle math/conversion errors at the comparison.
    ///       This is safe but unergonomic, and so SafeNum implements
    ///       PartialOrd with the following semantics:
    ///       * Given two SafeNums 'a' and 'b', if both a.is_valid() && b.is_valid(),
    ///         a.partial_cmp(b) == u64::try_from(a).unwrap().partial_cmp(b.try_into().unwrap())
    ///       * If either a.has_error() || b.has_error(),
    ///         a.partial_cmp(b) == None
    ///
    ///       The suggested safe pattern for using comparison is then like so:
    ///       // Instead of this...
    ///       let a: SafeNum = ...;
    ///       let b: SafeNum = ...;
    ///       if a < b {
    ///           // Or print a log message, or otherwise handle invalid state
    ///           return Err(...);
    ///       }
    ///       // Prefer this
    ///       if !(a >= b) {
    ///           // This handles both the case where a and b are valid and
    ///           // a is less than b AND the case where either has overflowed.
    ///           return Err(...);
    ///       }
    ///
    ///       This is **similar to**, but **not equivalent to** floating point NaN:
    ///       * NaN is NEVER equal to anything, not even itself.
    ///         SafeNum errors **are** equal to themselves.
    ///         This is useful for unit tests that verify that errors are 'sticky'.
    ///       * Both NaN and an errored SafeNum poison all subsequent operations.
    fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
        self.0.ok().zip(other.0.ok()).map(|(a, b)| a.cmp(&b))
    }
}

macro_rules! try_conversion_func {
    ($other_type:tt) => {
        impl TryFrom<SafeNum> for $other_type {
            type Error = Error;

            #[track_caller]
            fn try_from(val: SafeNum) -> Result<Self, Self::Error> {
                Self::try_from(val.0?).map_err(|_| Location::caller())
            }
        }
    };
}

macro_rules! conversion_func {
    ($from_type:tt) => {
        impl From<$from_type> for SafeNum {
            fn from(val: $from_type) -> SafeNum {
                Self(Ok(val.into()))
            }
        }

        try_conversion_func!($from_type);
    };
}

macro_rules! conversion_func_maybe_error {
    ($from_type:tt) => {
        impl From<$from_type> for SafeNum {
            #[track_caller]
            fn from(val: $from_type) -> Self {
                Self(u64::try_from(val).map_err(|_| Location::caller()))
            }
        }

        try_conversion_func!($from_type);
    };
}

macro_rules! arithmetic_impl {
    ($trait_name:ident, $op:ident, $assign_trait_name:ident, $assign_op:ident, $func:ident) => {
        impl<T> $trait_name<T> for SafeNum
        where
            SafeNum: From<T>,
        {
            type Output = Self;
            #[track_caller]
            fn $op(self, rhs: T) -> Self {
                let rhs = Self::from(rhs);

                match (self.0, rhs.0) {
                    (Err(_), _) => self,
                    (_, Err(_)) => rhs,
                    (Ok(lhs), Ok(rhs)) => Self(lhs.$func(rhs).ok_or(Location::caller())),
                }
            }
        }

        impl<T> $assign_trait_name<T> for SafeNum
        where
            SafeNum: From<T>,
        {
            #[track_caller]
            fn $assign_op(&mut self, rhs: T) {
                *self = self.$op(rhs)
            }
        }
    };
}

conversion_func!(u8);
conversion_func!(u16);
conversion_func!(u32);
conversion_func!(u64);
conversion_func_maybe_error!(usize);
conversion_func_maybe_error!(u128);
conversion_func_maybe_error!(i8);
conversion_func_maybe_error!(i16);
conversion_func_maybe_error!(i32);
conversion_func_maybe_error!(i64);
conversion_func_maybe_error!(i128);
conversion_func_maybe_error!(isize);
arithmetic_impl!(Add, add, AddAssign, add_assign, checked_add);
arithmetic_impl!(Sub, sub, SubAssign, sub_assign, checked_sub);
arithmetic_impl!(Mul, mul, MulAssign, mul_assign, checked_mul);
arithmetic_impl!(Div, div, DivAssign, div_assign, checked_div);
arithmetic_impl!(Rem, rem, RemAssign, rem_assign, checked_rem);

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_addition() {
        let a: SafeNum = 2100.into();
        let b: SafeNum = 12.into();
        assert_eq!(a + b, 2112.into());
    }

    #[test]
    fn test_subtraction() {
        let a: SafeNum = 667.into();
        let b: SafeNum = 1.into();
        assert_eq!(a - b, 666.into());
    }

    #[test]
    fn test_multiplication() {
        let a: SafeNum = 17.into();
        let b: SafeNum = 3.into();
        assert_eq!(a * b, 51.into());
    }

    #[test]
    fn test_division() {
        let a: SafeNum = 1066.into();
        let b: SafeNum = 41.into();
        assert_eq!(a / b, 26.into());
    }

    #[test]
    fn test_remainder() {
        let a: SafeNum = 613.into();
        let b: SafeNum = 10.into();
        assert_eq!(a % b, 3.into());
    }

    #[test]
    fn test_addition_poison() {
        let base: SafeNum = 2.into();
        let poison = base + SafeNum::MAX;
        assert!(u64::try_from(poison).is_err());

        let a = poison - 1;
        let b = poison - 2;

        assert_eq!(a, poison);
        assert_eq!(b, poison);
    }

    #[test]
    fn test_subtraction_poison() {
        let base: SafeNum = 2.into();
        let poison = base - SafeNum::MAX;
        assert!(u64::try_from(poison).is_err());

        let a = poison + 1;
        let b = poison + 2;

        assert_eq!(a, poison);
        assert_eq!(b, poison);
    }

    #[test]
    fn test_multiplication_poison() {
        let base: SafeNum = 2.into();
        let poison = base * SafeNum::MAX;
        assert!(u64::try_from(poison).is_err());

        let a = poison / 2;
        let b = poison / 4;

        assert_eq!(a, poison);
        assert_eq!(b, poison);
    }

    #[test]
    fn test_division_poison() {
        let base: SafeNum = 2.into();
        let poison = base / 0;
        assert!(u64::try_from(poison).is_err());

        let a = poison * 2;
        let b = poison * 4;

        assert_eq!(a, poison);
        assert_eq!(b, poison);
    }

    #[test]
    fn test_remainder_poison() {
        let base: SafeNum = 2.into();
        let poison = base % 0;
        assert!(u64::try_from(poison).is_err());

        let a = poison * 2;
        let b = poison * 4;

        assert_eq!(a, poison);
        assert_eq!(b, poison);
    }

    #[test]
    fn test_poison_comparisons() {
        let poison = SafeNum::MAX + 1;
        assert!(u64::try_from(poison).is_err());

        assert!(!(poison > SafeNum::ZERO));
        assert!(!(poison >= SafeNum::ZERO));
        assert!(!(poison < SafeNum::ZERO));
        assert!(!(poison <= SafeNum::ZERO));
        assert!(!(poison == SafeNum::ZERO));
        assert_ne!(poison, SafeNum::ZERO);
        assert_eq!(poison, poison);
        // No poison number is equal to anything but itself.
        assert_ne!(poison, SafeNum::MAX + 1);
    }

    macro_rules! conversion_test {
        ($name:ident, $type:ty) => {
            mod $name {
                use super::*;
                use core::convert::TryInto;

                #[test]
                fn test_between_safenum() {
                    let var: $type = 16;
                    let sn: SafeNum = var.into();
                    let res: $type = sn.try_into().unwrap();
                    assert_eq!(var, res);
                }

                #[test]
                fn test_arithmetic_safenum() {
                    let primitive: $type = ((((0 + 11) * 11) / 3) % 32) - 3;
                    let safe = ((((SafeNum::ZERO + $name::try_from(11u8).unwrap())
                        * $name::try_from(11u8).unwrap())
                        / $name::try_from(3u8).unwrap())
                        % $name::try_from(32u8).unwrap())
                        - $name::try_from(3u8).unwrap();
                    assert_eq!($name::try_from(safe).unwrap(), primitive);
                }
            }
        };
    }

    conversion_test!(u8, u8);
    conversion_test!(u16, u16);
    conversion_test!(u32, u32);
    conversion_test!(u64, u64);
    conversion_test!(u128, u128);
    conversion_test!(usize, usize);
    conversion_test!(i8, i8);
    conversion_test!(i16, i16);
    conversion_test!(i32, i32);
    conversion_test!(i64, i64);
    conversion_test!(i128, i128);
    conversion_test!(isize, isize);

    macro_rules! correctness_tests {
        ($name:ident, $operation:ident, $assign_operation:ident) => {
            mod $operation {
                use super::*;
                use core::ops::$name;

                #[test]
                fn test_correctness() {
                    let normal = 300u64;
                    let safe: SafeNum = normal.into();
                    let rhs = 7u64;
                    assert_eq!(
                        u64::try_from(safe.$operation(rhs)).unwrap(),
                        normal.$operation(rhs)
                    );
                }

                #[test]
                fn test_assign() {
                    let mut var: SafeNum = 2112.into();
                    let rhs = 666u64;
                    let expect = var.$operation(rhs);
                    var.$assign_operation(rhs);
                    assert_eq!(var, expect);
                }

                #[test]
                fn test_assign_poison() {
                    let mut var = SafeNum::MIN - 1;
                    let expected = var - 1;
                    var.$assign_operation(2);
                    // Poison saturates and doesn't perform additional changes
                    assert_eq!(var, expected);
                }
            }
        };
    }

    correctness_tests!(Add, add, add_assign);
    correctness_tests!(Sub, sub, sub_assign);
    correctness_tests!(Mul, mul, mul_assign);
    correctness_tests!(Div, div, div_assign);
    correctness_tests!(Rem, rem, rem_assign);

    #[test]
    fn test_round_down() {
        let x: SafeNum = 255.into();
        assert_eq!(x.round_down(32), 224.into());
        assert_eq!((x + 1).round_down(64), 256.into());
        assert_eq!(x.round_down(256), SafeNum::ZERO);
        assert!(x.round_down(SafeNum::MIN).has_error());
    }

    #[test]
    fn test_round_up() {
        let x: SafeNum = 255.into();
        assert_eq!(x.round_up(32), 256.into());
        assert_eq!(x.round_up(51), x);
        assert_eq!(SafeNum::ZERO.round_up(x), SafeNum::ZERO);
        assert!(SafeNum::MAX.round_up(32).has_error());
    }

    #[test]
    fn test_force_num() {
        let safe = SafeNum::from(16);
        let err = SafeNum::MAX + 1;
        let err_msg = "Overflow error";

        assert_eq!(force_num!(safe, u8, err_msg), Ok(16u8));
        assert_eq!(force_num!(err, u8, err_msg), Err(err_msg));
    }
}
