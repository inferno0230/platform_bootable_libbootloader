//! Set up global values for stack protector machinery.

#![no_std]

use efi_types::EfiSystemTable;

unsafe extern "C" {
    /// Pass a pointer to the system table to the stack protector functions.
    /// The stack protector functions make direct EFI calls to
    /// Simple Text Output Protocol and Runtime Services to avoid
    ///
    /// WARNING: set_system_table MUST be called before set_canary.
    pub fn set_system_table(systab: *mut EfiSystemTable);

    /// Set the global canary value.
    ///
    /// WARNING: The caller MUST NOT RETURN.
    /// The caller's canary check WILL FAIL!
    ///
    /// Note: Different platforms have slightly different (badly documented)
    /// canary semantics, but the following guidelines may be helpful:
    /// * The leftmost byte (and probably the second leftmost byte too) should be 00.
    ///   This helps protect against println attacks by providing a last-ditch
    ///   string null terminator.
    /// * The other bytes should be set to a random value at the very beginning of
    ///   program execution.
    ///   A compile-time static canary is straightforward to bypass.
    pub fn set_canary(canary: usize);
}
