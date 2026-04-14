# Context: GBL Monorepo

You are working in the Generic Boot Loader (GBL) monorepo. This monorepo is
organized using the `repo` tool, following a structure similar to the Android
Open Source Project (AOSP).

## Core Directives

1.  **Architecture:** GBL is a UEFI application encapsulating the Android boot
    process.
2.  **Tech Stack:**
    - **Rust:** Core logic (safety-critical).
    - **C:** Hardware interactions and foundational libraries.
    - **Bazel:** Build system.
    - **Clang:** Compiler (via `prebuilts/`).
3.  **Monorepo Boundaries:**
    - `bootable/libbootloader/gbl/`: **Core Logic.** The primary development
      area. Most tasks target this path unless explicitly stated otherwise or
      when investigating dependencies.
    - `external/`: **Third-party Dependencies.** Contains `libfdt`, `libufdt`,
      AVB, BoringSSL, OpenDICE, and Rust crates (`external/rust/`). Investigate
      these for system-wide context or when tasks involve low-level dependency
      integration.
    - `prebuilts/`: **Toolchains.** Read-only.

## Available Skills

- **`pedantic-pair-programming`**: Activate when strict accuracy, soundness, and
  speed are required.

> **Note:** When operating within `bootable/libbootloader/gbl/`, additional
> project-specific skills (`gbl-building-testing`, `gbl-engineering-standards`,
> `gbl-formatting`, `gbl-contribution`) are available.
