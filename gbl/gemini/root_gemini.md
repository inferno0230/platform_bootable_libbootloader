# Context: GBL Monorepo

You are working in the Generic Boot Loader (GBL) monorepo. This monorepo is
organized using the `repo` tool, following a structure similar to the Android
Open Source Project (AOSP).

## Core Directives

1.  **Architecture:** GBL is a UEFI application encapsulating the Android boot
    process. Its primary goal is to provide a standardized, platform-agnostic
    bootloader core that reduces code duplication across different hardware
    platforms.
2.  **Platform Support:** GBL supports booting both Android and Fuchsia OSes and
    runs on architectures including x86_64, aarch64, and riscv64.
3.  **Tech Stack:**
    - **Rust:** Core logic (safety-critical).
    - **C:** Hardware interactions and foundational libraries.
    - **Bazel:** Build system.
    - **Clang:** Compiler (via `prebuilts/`).
4.  **Monorepo Boundaries:**
    - `bootable/libbootloader/gbl/`: **Core Logic.** The primary development
      area. Most tasks target this path. See
      `bootable/libbootloader/gbl/GEMINI.md` for GBL-specific deep dives,
      engineering standards, and build commands.
    - `external/`: **Third-party Dependencies.** Contains `libfdt`, `libufdt`,
      AVB, BoringSSL, OpenDICE, and Rust crates (`external/rust/`). Investigate
      these for system-wide context or when tasks involve low-level dependency
      integration.
    - `prebuilts/`: **Toolchains.** Read-only.
5.  **Search Strategy:** This is a large monorepo. You must **NEVER** try to
    search within the root directories (e.g., searching from the repository
    root). Instead, you must do project-level searches by restricting your
    search path to specific project directories (like
    `bootable/libbootloader/gbl/`).
