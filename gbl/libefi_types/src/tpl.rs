// Copyright 2025, The Android Open Source Project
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

//! Utilities for controlling the UEFI TPL execution level.

use crate::defs::{EfiBootService, EfiTpl};

/// A trait to wrap raising and restoring the UEFI TPL.
///
/// See [TplScope] for a helper struct to use this trait.
#[cfg_attr(feature = "mocks", mockall::automock)]
pub trait TplControl {
    /// Raises the TPL.
    ///
    /// This should be used only to guard critical sections, most execution
    /// should be done at the lowest possible TPL.
    ///
    /// # Arguments
    ///
    /// * `tpl`: desired TPL
    ///
    /// # Returns
    ///
    /// The previous TPL. This function cannot fail.
    ///
    /// # Safety
    ///
    /// `tpl` must be a valid TPL level >= the current TPL, the UEFI spec states
    /// it is undefined behavior to attempt to lower the TPL with this function.
    ///
    /// Note that there is not an API to check the current TPL, but each
    /// protocol has a maximum allowed TPL, so within a protocol implementation
    /// it's safe to raise the TPL to the protocol's max or above, which amounts
    /// to entering the critical section for that protocol.
    unsafe fn raise_tpl(&self, tpl: EfiTpl) -> EfiTpl;

    /// Restores the TPL to a previous value.
    ///
    /// # Arguments
    ///
    /// * `tpl`: the TPL to restore
    ///
    /// # Safety
    ///
    /// The provided `tpl` must come from a previous call to [raise_tpl()].
    unsafe fn restore_tpl(&self, tpl: EfiTpl);
}

/// A [TplControl] implementation for the C [EfiBootService] struct.
impl TplControl for EfiBootService {
    unsafe fn raise_tpl(&self, tpl: EfiTpl) -> EfiTpl {
        // SAFETY: we've encoded the UEFI requirements in [raise_tpl()] docs.
        unsafe { self.raise_tpl.unwrap()(tpl) }
    }

    unsafe fn restore_tpl(&self, tpl: EfiTpl) {
        // SAFETY: we've encoded the UEFI requirements in [restore_tpl()] docs.
        unsafe { self.restore_tpl.unwrap()(tpl) }
    }
}

/// If a type T implements [TplControl], `&T` should also.
///
/// This allows [TplScope] to either borrow or own a [TplControl].
impl<T: TplControl> TplControl for &T {
    unsafe fn raise_tpl(&self, tpl: EfiTpl) -> EfiTpl {
        // SAFETY: forwarding to underlying object with the same safety properties.
        unsafe { (*self).raise_tpl(tpl) }
    }

    unsafe fn restore_tpl(&self, tpl: EfiTpl) {
        // SAFETY: forwarding to underlying object with the same safety properties.
        unsafe { (*self).restore_tpl(tpl) }
    }
}

/// A struct that raises the TPL on creation, and restores it on drop.
///
/// This can either borrow or own a [TplControl]. Borrowing will generally be
/// more useful for clients who will want to pass in a reference to the
/// [EfiBootService] struct, but providers may find it simpler to create and
/// pass ownership of a small or zero-sized object which directly modifies
/// system configuration to avoid dealing with borrow lifetimes.
pub struct TplScope<T: TplControl> {
    tpl_control: T,
    restore_tpl: EfiTpl,
}

impl<T: TplControl> TplScope<T> {
    /// Creates a new [TplScope].
    ///
    /// # Arguments
    ///
    /// * `tpl`: desired TPL
    ///
    /// # Safety
    ///
    /// `tpl` must be a valid TPL level >= the current TPL, the UEFI spec states
    /// it is undefined behavior to attempt to lower the TPL with this function.
    pub unsafe fn new(tpl_control: T, tpl: EfiTpl) -> Self {
        // SAFETY: function safety requires `tpl` >= the current TPL.
        let restore_tpl = unsafe { tpl_control.raise_tpl(tpl) };
        Self { tpl_control, restore_tpl }
    }
}

impl<T: TplControl> Drop for TplScope<T> {
    fn drop(&mut self) {
        // SAFETY: `self.restore_tpl` is the value returned from `raise_tpl()`.
        unsafe { self.tpl_control.restore_tpl(self.restore_tpl) };
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::defs::{EFI_TPL_APPLICATION, EFI_TPL_CALLBACK, EFI_TPL_NOTIFY};
    use mockall::predicate::eq;
    use std::cell::Cell;

    #[test]
    fn tpl_control_for_efi_boot_service() {
        // Create some data that can be modified from raw C functions.
        thread_local! {
            static CURRENT_TPL: Cell<EfiTpl> = Cell::new(EFI_TPL_APPLICATION);
        }

        // Fake functions that just update the `CURRENT_TPL` variable.
        unsafe extern "efiapi" fn raise_tpl(new_tpl: EfiTpl) -> EfiTpl {
            CURRENT_TPL.replace(new_tpl)
        }
        unsafe extern "efiapi" fn restore_tpl(old_tpl: EfiTpl) {
            CURRENT_TPL.set(old_tpl)
        }

        let boot_service = EfiBootService {
            raise_tpl: Some(raise_tpl),
            restore_tpl: Some(restore_tpl),
            ..Default::default()
        };

        // Check that our `TplControl` trait implementation for `EfiBootService`
        // calls the functions we expect.
        assert_eq!(CURRENT_TPL.get(), EFI_TPL_APPLICATION);
        // SAFETY: Our fake implementation is always safe for any TPL value.
        let old_tpl = unsafe { TplControl::raise_tpl(&boot_service, EFI_TPL_CALLBACK) };
        assert_eq!(CURRENT_TPL.get(), EFI_TPL_CALLBACK);
        assert_eq!(old_tpl, EFI_TPL_APPLICATION);
        // SAFETY: We're restoring the value we got from `raise_tpl()`.
        unsafe { TplControl::restore_tpl(&boot_service, old_tpl) };
        assert_eq!(CURRENT_TPL.get(), EFI_TPL_APPLICATION);
    }

    #[test]
    fn tpl_scope_borrows_control() {
        let mut mock = MockTplControl::new();
        mock.expect_raise_tpl().with(eq(EFI_TPL_NOTIFY)).times(1).return_const(EFI_TPL_CALLBACK);
        mock.expect_restore_tpl().with(eq(EFI_TPL_CALLBACK)).times(1).return_const(());

        // SAFETY: MockTplControl is always safe for any TPL value.
        unsafe { TplScope::new(&mock, EFI_TPL_NOTIFY) };
    }

    #[test]
    fn tpl_scope_owns_control() {
        let mut mock = MockTplControl::new();
        mock.expect_raise_tpl().with(eq(EFI_TPL_NOTIFY)).times(1).return_const(EFI_TPL_CALLBACK);
        mock.expect_restore_tpl().with(eq(EFI_TPL_CALLBACK)).times(1).return_const(());

        // SAFETY: MockTplControl is always safe for any TPL value.
        unsafe { TplScope::new(mock, EFI_TPL_NOTIFY) };
    }
}
