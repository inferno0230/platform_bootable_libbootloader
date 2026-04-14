# Context: Generic Bootloader (GBL) Core Project

You are working within the core codebase of the Generic Bootloader (GBL). 

## Architecture & Design

*   **Role:** UEFI application standardizing the boot process for Android and Fuchsia.
*   **Design:** Platform-agnostic core logic. Connects to EFI APIs strictly through a platform hook model. 
*   **Goal:** Reduce code duplication in board-specific firmware.

## Directory Structure Map

*   `docs/`: User-facing documentation (for device makers).
*   `efi/`: UEFI application binaries.
*   `lib*/`: Independent libraries prioritized for modularity.
*   `libefi/`: Platform hooks connecting `libgbl` to EFI.
*   `libefi_types/`: EFI C declarations and Rust wrappers (No logic).
*   `libgbl/`: Core platform-agnostic logic.

## Available Skills (Project-Specific)

Activate these skills when performing related tasks in this project:

- **`gbl-building-testing`**: Building EFI binaries and running tests via Bazel.
- **`gbl-engineering-standards`**: `no_std` rules, error handling, and thread safety.
- **`gbl-formatting`**: Guidelines and commands for formatting code and documentation in the GBL project.
- **`gbl-contribution`**: Branching (`repo`), code review (`Gerrit`), and commit formatting.