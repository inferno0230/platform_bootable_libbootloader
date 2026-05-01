// Copyright (C) 2026 The Android Open Source Project
//
// Startup assembly for position independent custom test kernel.

.section .text.start, "ax", %progbits
.global _start
.hidden _start

_start:
    // Get current programmatic offset (runtime base of image data).
    // The `adr` instruction is PC relative and retrieves address of _start.
    adr x0, _start

    // Get current programmatic address of dynamic segment.
    // `_DYNAMIC` is provided by the linker and holds relative offsets to preferred base.
    adrp x1, _DYNAMIC
    add x1, x1, :lo12:_DYNAMIC

    // Call ApplyRelocation(program_base, dynamic_section) in relocation.cpp
    bl ApplyRelocation

    // Now the runtime is successfully relocated. Pass Execution to C code.
    bl kernel_main

spin:
    b spin
