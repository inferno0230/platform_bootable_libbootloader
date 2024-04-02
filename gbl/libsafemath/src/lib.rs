//! # safemath library
//!
//! This library provides an API to safely work with integer numbers. At a high level, all math
//! operations are checked by default rather than having to remember to call specific `checked_*`
//! functions, so that the burden is on the programmer if they want to perform unchecked math
//! rather than the other way around:
//!
//! ```
//! # use safemath::SafeNum;
//!
//! let safe_max = SafeNum::new(0xFFu8);
//! let result = safe_max + 1u8;
//! assert!(result.is_err());
//! ```
//!
//! In addition to checked-by-default, the API exposed here support more natural usage than the
//! `checked_*` functions by allowing chaining of operations without having to check the result
//! at each step. This is similar to how floating-point `NaN` works - you can continue to use the
//! value, but continued operations will just propagate `NaN`.
//!
//! ## Type intermixing
//!
//! ### Different sizes
//!
//! [SafeNum] supports intermixing numeric types of different sizes, with the left-hand operand
//! providing the final type.
//!
//! TODO: do we actually want this? It seems confusing and bad that (x + y) and (y + x) both
//! compile just fine but could give different values. I do want the unsigned/signed support
//! below though which only seems possible if we ruin commutivity like this, since it necessarily
//! gives a different result depending on order. Maybe only support same-type raw operations but
//! provide specific functions for auto-convert e.g. `x.safe_add(y)`?
//!
//! ### Unsigned/signed
//!
//! The API also protects against incorrect intermixing of unsigned/signed such as:
//!
//! ```should_panic
//! # fn get_some_i32_value() -> i32 { -20 }
//!
//! let x = 100u32;
//! let y = get_some_i32_value();
//!
//! let x = x + (y as u32);
//! ```
//!
//! If `get_some_i32_value()` in the above example returns a negative number, this code will panic
//! in debug mode, or silently produce an incorrect value in release mode.
//!
//! Using [SafeNum] instead allows adding differently signed numbers directly, handling negative
//! numbers appropriately by turning it into unsigned subtraction:
//!
//! ```
//! # use safemath::SafeNum;
//! # fn get_some_i32_value() -> i32 { -20 }
//!
//! let x = SafeNum::new(100u32);
//! let y = get_some_i32_value();
//!
//! let x = x + y;
//! ```

#![no_std]

use core::{
    fmt::Debug,
    ops::{Add, Deref, Sub},
};

/// Error if an arithmetic operation fails.
// TODO: is it possible to somehow capture the failure site, so that debugging can
// easily identify where the math broke down?
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Error {
    Addition,
    Subtraction,
    Conversion,
}

/// Alias for our `Result` type wrapping [Error].
pub type Result<T> = core::result::Result<T, Error>;

/// Wraps a type `T` to allow safely chaining math operations by default.
#[derive(Debug)]
pub struct SafeNum<T> {
    result: Result<T>,
}

impl<T> SafeNum<T> {
    /// Creates a new [SafeNum] with valid contents; identical to [SafeNum::from].
    pub fn new(value: T) -> Self {
        value.into()
    }

    /// Creates a new [SafeNum] with [Error] contents.
    pub fn error(error: Error) -> Self {
        Self { result: Err(error) }
    }

    // TODO: would a `check()` function be useful that returns `Result<(), Error>`? Could be
    // used instead of `.result()` if `T` isn't `Copy`, maybe also allow injecting error
    // data at the check site?
}

/// [SafeNum] can implicitly deref to a [Result].
///
/// This allows users to call [Result] APIs directly on the [SafeNum] for convenience.
impl<T> Deref for SafeNum<T> {
    type Target = Result<T>;

    fn deref(&self) -> &Self::Target {
        &self.result
    }
}

/// [SafeNum] gets [Clone] if `T` has it.
impl<T: Clone> Clone for SafeNum<T> {
    fn clone(&self) -> Self {
        Self {
            result: self.result.clone(),
        }
    }
}

/// [SafeNum] gets [Copy] if `T` has it.
impl<T: Copy> Copy for SafeNum<T> {}

impl<T: Copy> SafeNum<T> {
    /// Returns a copy of the current [Result].
    ///
    /// Since [SafeNum] implements [Deref] to [Result], in many cases callers can just use [Result]
    /// APIs directly:
    ///
    /// ```
    /// # use safemath::SafeNum;
    /// let x = SafeNum::new(4);
    /// let x_raw = x.unwrap();
    /// ```
    ///
    /// But there are a few cases that [Deref] doesn't work and we need a [Result] object directly,
    /// such as early-return with the `?` operator:
    ///
    /// ```
    /// # use safemath::SafeNum;
    ///
    /// fn foo() -> safemath::Result<i32> {
    ///   let x = SafeNum::new(2);
    ///   // ... do some math on x ...
    ///   x.result()?;
    ///   // ... code we don't want to execute if x is already invalid ...
    ///   x.result()
    /// }
    /// ```
    ///
    /// This function is only available if `T` implements [Copy].
    pub fn result(&self) -> Result<T> {
        self.result
    }

    /// Returns a copy of the current [Result] as a specific type.
    ///
    /// Similar to [SafeNum::result()] but this supports safe type conversion if you want to get
    /// the value as a different type than the internal data:
    ///
    /// ```
    /// # use safemath::SafeNum;
    ///
    /// fn foo() -> safemath::Result<i32> {
    ///   // 64-bit internal storage for maximum calculation range.
    ///   let x = SafeNum::<i64>::new(0);
    ///   // ... do some math on x ...
    ///   // Provide the final result as the required (smaller) type, or `Error::Conversion` if
    ///   // it doesn't fit.
    ///   x.result_as()
    /// }
    /// ```
    ///
    /// This function is only available if `T` implements [Copy].
    pub fn result_as<U: TryFrom<T>>(&self) -> Result<U> {
        self.result?.try_into().or(Err(Error::Conversion)).into()
    }
}

/// Creates a [SafeNum] from a raw `T`; identical to [SafeNum::new].
impl<T> From<T> for SafeNum<T> {
    fn from(value: T) -> Self {
        Self { result: Ok(value) }
    }
}

/// Creates a [SafeNum] from a [Result].
impl<T> From<Result<T>> for SafeNum<T> {
    fn from(result: Result<T>) -> Self {
        Self { result }
    }
}

/// If `T` implements [PartialEq], [SafeNum] can [PartialEq] to another [SafeNum].
///
/// ```
/// # use safemath::SafeNum;
///
/// let x = SafeNum::new(10) + 20;
/// let y = SafeNum::new(30);
/// assert_eq!(x, y);
/// ```
impl<T: PartialEq> PartialEq for SafeNum<T> {
    fn eq(&self, other: &Self) -> bool {
        self.result == other.result
    }
}

/// If `T` implements [PartialEq], [SafeNum] can [PartialEq] to [Result].
///
/// ```
/// # use safemath::SafeNum;
///
/// assert_eq!(SafeNum::new(10) + 20, Ok(30));
/// ```
impl<T: PartialEq> PartialEq<Result<T>> for SafeNum<T> {
    fn eq(&self, other: &Result<T>) -> bool {
        self.result == *other
    }
}

/// If `T` implements [PartialEq], [SafeNum] can [PartialEq] to `T`.
///
/// ```
/// # use safemath::SafeNum;
///
/// assert_eq!(SafeNum::new(10) + 20, 30);
/// ```
impl<T: PartialEq> PartialEq<T> for SafeNum<T> {
    fn eq(&self, other: &T) -> bool {
        self.result.as_ref() == Ok(other)
    }
}

/// Calls the given macro for all the signed numeric types.
///
/// The signed type is appended to the end of the macro argument list to support chaining. Note
/// that because of the way these nested macros expand, args will be appended outside-in (reading
/// order) rather than inside-out (function call order):
///
/// ```
/// # #[macro_use] extern crate safemath;
///
/// # macro_rules! my_macro {
/// #     ($x:literal, $a:ty, $b:ty) => {}
/// # }
///
/// // Signed outside, unsigned inside.
/// macro_for_signed_types!(macro_for_unsigned_types, my_macro, 42);
///
/// // Expands to signed first, unsigned last:
/// my_macro!(42, i8, u8);
/// my_macro!(42, i8, u16);
/// // ...etc...
/// my_macro!(42, i16, u8);
/// my_macro!(42, i16, u16);
/// // ...etc...
/// ```
///
/// # Arguments
/// * `macro_name`: the macro to call for each signed numeric type.
/// * `args`: the remaining arguments to pass to the given macro, appended with the signed type.
#[macro_export]
macro_rules! macro_for_signed_types {
    ($macro_name:ident, $( $args:tt )*) => {
        $macro_name!($( $args )*, i8);
        $macro_name!($( $args )*, i16);
        $macro_name!($( $args )*, i32);
        $macro_name!($( $args )*, i64);
        $macro_name!($( $args )*, isize);
    };
}

/// Calls the given macro for all the unsigned numeric types.
///
/// See [macro_for_signed_types] for more info.
///
/// # Arguments
/// * `macro_name`: the macro to call for each unsigned numeric type.
/// * `args`: the remaining arguments to pass to the given macro, appended with the unsigned type.
#[macro_export]
macro_rules! macro_for_unsigned_types {
    ($macro_name:ident, $( $args:tt )*) => {
        $macro_name!($( $args )*, u8);
        $macro_name!($( $args )*, u16);
        $macro_name!($( $args )*, u32);
        $macro_name!($( $args )*, u64);
        $macro_name!($( $args )*, usize);
    };
}

/// Implements a single [SafeNum] trait.
///
/// # Arguments
/// * `trait_name`: the trait to implement (e.g. `Add`).
/// * `trait_fn`: the trait function name (e.g. `add`).
/// * `checked_fn`: the checked function to call directly on numeric types (e.g. `checked_add`).
/// * `error_type`: the [Error] to use on failure.
/// * `self_type`: the [SafeNum] numeric type.
/// * `rhs_type`: the right-hand-side operand numeric type.
macro_rules! impl_safenum_trait {
    ($trait_name:ident, $trait_fn:ident, $checked_fn:ident, $error_type:expr, $self_type:ty, $rhs_type:ty) => {
        /// SafeNum <op> SafeNum -> SafeNum.
        impl $trait_name<SafeNum<$rhs_type>> for SafeNum<$self_type> {
            type Output = Self;

            fn $trait_fn(self, rhs: SafeNum<$rhs_type>) -> Self::Output {
                // Small closure here so we can use `?` to return `Result`, then convert the
                // `Result` to `Self`.
                (|| {
                    let value = self.result?;
                    let rhs_value = rhs.result_as().or(Err($error_type))?;
                    value.$checked_fn(rhs_value).ok_or($error_type)
                })()
                .into()
            }
        }

        /// SafeNum <op> raw -> SafeNum.
        impl $trait_name<$rhs_type> for SafeNum<$self_type> {
            type Output = Self;

            fn $trait_fn(self, rhs: $rhs_type) -> Self::Output {
                // Bounce into the SafeNum/SafeNum implementation above.
                self.$trait_fn(SafeNum::new(rhs))
            }
        }
    };
}

/// Implements all [SafeNum] operations.
///
/// # Arguments
/// * `add_fn`: the safe addition function to call directly on numeric types.
/// * `sub_fn`: the safe subtraction function to call directly on numeric types.
/// * `self_type`: the [SafeNum] numeric type.
/// * `rhs_type`: the right-hand-side operand numeric type.
macro_rules! impl_safenum_ops {
    ($add_fn:ident, $sub_fn:ident, $self_type:ty, $rhs_type:ty) => {
        impl_safenum_trait!(Add, add, $add_fn, Error::Addition, $self_type, $rhs_type);
        impl_safenum_trait!(Sub, sub, $sub_fn, Error::Subtraction, $self_type, $rhs_type);
    };
}

macro_for_unsigned_types!(
    macro_for_unsigned_types,
    impl_safenum_ops,
    checked_add,
    checked_sub
);
macro_for_unsigned_types!(
    macro_for_signed_types,
    impl_safenum_ops,
    checked_add_signed,
    checked_sub_signed
);
macro_for_signed_types!(
    macro_for_signed_types,
    impl_safenum_ops,
    checked_add,
    checked_sub
);
macro_for_signed_types!(
    macro_for_unsigned_types,
    impl_safenum_ops,
    checked_add_unsigned,
    checked_sub_unsigned
);

/// Trait to add a `checked_sub_signed()` function.
///
/// For whatever reason, the numeric types have the other three functions:
/// * [i32::checked_add_unsigned]
/// * [i32::checked_sub_unsigned]
/// * [u32::checked_add_signed]
/// But unsigned `checked_sub_signed()` seems to be missing.
///
/// `checked_add_signed(-rhs)` almost works, but the `MIN` case can't be negated, so we need to
/// be a little more careful.
trait CheckedSubSigned<T>: Sized {
    fn checked_sub_signed(self, rhs: T) -> Option<Self>;
}

macro_rules! impl_checked_sub_signed {
    ($unsigned_type:ty, $signed_type:ty) => {
        impl CheckedSubSigned<$signed_type> for $unsigned_type {
            fn checked_sub_signed(self, rhs: $signed_type) -> Option<Self> {
                // abs_diff() converts to unsigned, properly handling the MIN case.
                let rhs_abs = rhs.abs_diff(0);
                match rhs < 0 {
                    true => self.checked_add(rhs_abs),
                    false => self.checked_sub(rhs_abs),
                }
            }
        }
    };
}

impl_checked_sub_signed!(u8, i8);
impl_checked_sub_signed!(u16, i16);
impl_checked_sub_signed!(u32, i32);
impl_checked_sub_signed!(u64, i64);
impl_checked_sub_signed!(usize, isize);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deref_safenum_as_result() {
        // Implementing `Deref` to `Result` should allow `SafeNum` to call `Result` APIs directly.
        assert_eq!(SafeNum::new(4).unwrap(), 4);
        assert_eq!(
            SafeNum::<i32>::error(Error::Addition).unwrap_err(),
            Error::Addition
        );
    }

    #[test]
    fn check_sub_signed() {
        // Success.
        assert_eq!(10u32.checked_sub_signed(1), Some(9));
        assert_eq!(10u32.checked_sub_signed(-1), Some(11));

        // Overflow and underflow.
        assert_eq!(u32::MAX.checked_sub_signed(-1), None);
        assert_eq!(u32::MIN.checked_sub_signed(1), None);

        // Non-negatable signed value.
        assert_eq!(0u32.checked_sub_signed(i32::MIN), Some(0x8000_0000));
    }

    // We run more thorough tests on all types using macros below, but since macros are a little
    // harder to read it's useful to have some basic tests here written out explicitly.
    #[test]
    fn safenum_add_safenum() {
        assert_eq!(SafeNum::new(4) + SafeNum::new(3), Ok(7));
        assert_eq!(
            SafeNum::new(i32::MAX) + SafeNum::new(1),
            Err(Error::Addition)
        );
    }

    #[test]
    fn safenum_add_raw() {
        assert_eq!(SafeNum::new(4) + 3, Ok(7));
        assert_eq!(SafeNum::new(4) + i32::MAX, Err(Error::Addition));
    }

    #[test]
    fn safenum_sub_safenum() {
        assert_eq!(SafeNum::new(4) - SafeNum::new(3), Ok(1));
        assert_eq!(
            SafeNum::new(i32::MIN) - SafeNum::new(1),
            Err(Error::Subtraction)
        );
    }

    #[test]
    fn safenum_sub_raw() {
        assert_eq!(SafeNum::new(4) - 3, Ok(1));
        assert_eq!(SafeNum::new(i32::MIN) - 1, Err(Error::Subtraction));
    }

    #[test]
    fn safenum_result_as() {
        let safe = SafeNum::new(-1000);

        assert_eq!(safe.result_as::<u8>(), Err(Error::Conversion));
        assert_eq!(safe.result_as::<u32>(), Err(Error::Conversion));
        assert_eq!(safe.result_as::<u64>(), Err(Error::Conversion));

        assert_eq!(safe.result_as::<i8>(), Err(Error::Conversion));
        assert_eq!(safe.result_as::<i32>(), Ok(-1000));
        assert_eq!(safe.result_as::<i64>(), Ok(-1000));
    }

    #[test]
    fn safenum_error_priority() {
        let addition_error = SafeNum::<i32>::error(Error::Addition);
        let conversion_error = SafeNum::<i32>::error(Error::Conversion);

        // If the LHS is already an error, we should always keep that error.
        assert_eq!(addition_error - conversion_error, addition_error);
        assert_eq!(addition_error + 0, addition_error);

        // The first error we hit in a chained equation should be the final error.
        assert_eq!(SafeNum::new(10u8) + 5 - 20 + 40, Err(Error::Subtraction));
    }

    /// Calls the given macro for all the numeric types.
    macro_rules! macro_for_all_types {
        ($macro_name:ident, $( $args:tt )*) => {
            macro_for_signed_types!($macro_name, $( $args )*);
            macro_for_unsigned_types!($macro_name, $( $args )*);
        };
    }

    /// Writes tests for a [SafeNum] operation.
    ///
    /// This will write some code that tests the given equation for both operands as [SafeNum],
    /// as well as one [SafeNum] and one raw value.
    ///
    /// # Arguments
    /// * `[...]`: a bracketed equation to use as the test, for example `[2 + 3 = 5]`.
    /// * `safe_type`: the type to use for the left-hand-side [SafeNum] operand.
    /// * `rhs_type`: the type to use for the right-hand-side operand.
    macro_rules! op_test {
        ([$safe_val:literal $op:tt $rhs_val:literal = $result:literal], $safe_type:ty, $rhs_type:ty) => {
            let safe = SafeNum::<$safe_type>::new($safe_val);
            let rhs = <$rhs_type>::try_from($rhs_val).unwrap();
            // SafeNum <op> SafeNum.
            assert_eq!(safe $op SafeNum::new(rhs), Ok($result));
            // SafeNum <op> raw.
            assert_eq!(safe $op rhs, Ok($result));
        };
    }

    #[test]
    fn safenum_add() {
        macro_for_all_types!(macro_for_all_types, op_test, [10 + 5 = 15]);
        macro_for_all_types!(macro_for_signed_types, op_test, [10 + -5 = 5]);
    }

    #[test]
    fn signed_safenum_add() {
        macro_for_signed_types!(macro_for_all_types, op_test, [-10 + 15 = 5]);
        macro_for_signed_types!(macro_for_signed_types, op_test, [-10 + -5 = -15]);
    }

    #[test]
    fn safenum_sub() {
        macro_for_all_types!(macro_for_all_types, op_test, [15 - 5 = 10]);
        macro_for_all_types!(macro_for_signed_types, op_test, [10 - -5 = 15]);
    }

    #[test]
    fn signed_safenum_sub() {
        macro_for_signed_types!(macro_for_all_types, op_test, [-10 - 5 = -15]);
        macro_for_signed_types!(macro_for_signed_types, op_test, [-15 - -5 = -10]);
    }

    /// Writes tests for [SafeNum] errors.
    ///
    /// # Arguments
    /// * leading comma (TODO: consider making this optional in the macros)
    /// * `safe_type`: the [SafeNum] numeric type to test.
    macro_rules! error_test {
        (, $safe_type:ty) => {
            let min = SafeNum::new(<$safe_type>::MIN);
            let max = SafeNum::new(<$safe_type>::MAX);

            assert_eq!(max + 1, Err(Error::Addition));
            assert_eq!(min + -1, Err(Error::Addition));

            assert_eq!(min - 1, Err(Error::Subtraction));
            assert_eq!(max - -1, Err(Error::Subtraction));
        };
    }

    #[test]
    fn error_conditions() {
        macro_for_all_types!(error_test,);
    }
}
