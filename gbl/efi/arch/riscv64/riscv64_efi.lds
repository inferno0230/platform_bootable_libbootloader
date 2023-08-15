/* Copyright 2023 The Fuchsia Authors. All rights reserved.
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

OUTPUT_FORMAT("elf64-littleriscv", "elf64-littleriscv", "elf64-littleriscv")
OUTPUT_ARCH(riscv)
SECTIONS
{
  .efi_header 0x0 : {
    /* This is our PE/COFF header. Always keep it. */
    KEEP(*(.efi_header))
  }

  .text : {
    *(.text)
    *(.text.*)
    . = ALIGN(8);
  }

  .interp : { *(.interp) }

  /* Dyanmic sections which may involve in relocation */
  .data.rel.ro : { *(.data.rel.ro*) }
  .dynamic  : { *(.dynamic*) }
  .got : { *(.got*) }
  .dynsym  : { *(.dynsym) }
  .dynstr  : { *(.dynstr) }
  .relr.dyn  : { *(.relr.dyn) }
  .gnu.hash  : { *(.gnu.hash) }

  .eh_frame_hdr : { *(.eh_frame_hdr) }
  .eh_frame : { *(.eh_frame) }

  . = ALIGN(4096);
  .data : {
    *(.rodata*)
    *(.data*)
    *(.sdata)

    /*
    Tranditionally bss section are stuffed into .data section becase
    some PE32+ loader doesn't support a separate bss section.
    */
		. = ALIGN(16);
    *(.sbss)
    *(.scommon)
    *(.dynbss)
    *(.bss)
    *(.bss.*)
    *(COMMON)
  }

  . = ALIGN(4096);
	.note.gnu.build-id : { *(.note.gnu.build-id) }

  /DISCARD/ : {
    *(.debug*)
    *(.comment)
  }

  _end = .;
}
