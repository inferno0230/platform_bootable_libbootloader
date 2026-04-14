---
name: gbl-engineering-standards
description:
  Strict architectural constraints, environment configurations, and error
  handling patterns for GBL code.
---

# Skill: GBL Engineering Standards

Enforce these standards when writing or modifying GBL code.

## 1. Environment Constraints

- **Target:** Bare-metal UEFI.
- **Rust `no_std`:** Production code MUST declare
  `#![cfg_attr(not(test), no_std)]`. Rely exclusively on `core` and `alloc`.
- **Memory Allocation:** Dynamic allocations (hooked into UEFI) are available
  but highly discouraged in production, where stack allocation is preferred. In
  tests, however, dynamic allocation is perfectly acceptable.

## 2. Testing Constraints

- **Target:** Hosted environment with `std` enabled.
- **Strategy:** Heavily mock UEFI services.
- **Concurrency:** The test runner is multi-threaded. Use `Arc`, `Mutex`, or
  `thread_local!` when testing code that interacts with global state (e.g.,
  panic hooks) to prevent race conditions.

## 3. Error Handling

- **No Panics:** Avoid `panic!`, `unwrap()`, or `expect()` in production. These
  cause silent hangs in UEFI.
- **Recoverable Errors:** Return `Result`.
- **Fatal Errors:** Use the `report_error_and_reset` pattern and ensure a
  GBL-specific error tag is provided.
