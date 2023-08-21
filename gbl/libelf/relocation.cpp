/*
 * Copyright (C) 2023 The Android Open Source Project
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

#include <stddef.h>
#include <stdint.h>

#include "libelf/elf.h"

#include "elf/relocation.h"

#ifdef HOST_TOOLING
#include <stdio.h>
#include <stdlib.h>
#define RELOCATION_PRINTF(...) fprintf(stderr, __VA_ARGS__)
#define RELOCATION_PANICS() \
  { exit(1); }
#else
#define RELOCATION_PRINTF(...)
#define RELOCATION_PANICS() \
  {                         \
    while (true) {          \
    }                       \
  }
#endif

#define RELOCATION_ASSERT(cond)                                                        \
  {                                                                                    \
    if (!(cond)) {                                                                     \
      RELOCATION_PRINTF("%s:%d. Assert failed \"(%s)\"\n", __FILE__, __LINE__, #cond); \
      RELOCATION_PANICS();                                                             \
    }                                                                                  \
  }

namespace {

Elf64_Sxword GetRelxAddend(Elf64_Rela entry, uint64_t*) {
  return entry.r_addend;
}
Elf64_Sxword GetRelxAddend(Elf64_Rel, uint64_t* addr) {
  return *addr;
}

// Perform relocation fixup for the given RELA/REL relocation table.
//
// For more information about REL/RELA relocation, see the Relocation and Dynamic linking
// related sections in System V ABI (https://www.sco.com/developers/gabi/latest/contents.html)
template <typename T>
void FixUpRelxTable(uintptr_t program_base, [[maybe_unused]] const Elf64_Sym* symtab,
                    uintptr_t table_addr, size_t size) {
  size_t num_entries = size / sizeof(T);
  const T* table = reinterpret_cast<const T*>(table_addr);
  for (size_t i = 0; i < num_entries; i++) {
    const T& entry = table[i];
    // Type of the relocation. It determines the calculation.
    uint64_t reloc_type = entry.r_info & 0xffffffff;
    // Address for storing the new calculated address.
    uint64_t* addr = reinterpret_cast<uint64_t*>(program_base + entry.r_offset);
    // Addend value. For RELA, it comes from the entry. For REL, it's the current
    // value at address `addr`.
    Elf64_Sxword addend = GetRelxAddend(entry, addr);
    // Index of the corresponding symbol in the symbol table.
    // Certain type of relocation requires to modify symbol table. Keep this here
    // for reference.
    [[maybe_unused]] size_t symbol_index = entry.r_info >> 32;

    // Now process the various type of relocation.
    //
    // For documents about AARCH64 relocation, see
    // https://github.com/ARM-software/abi-aa/blob/main/aaelf64/aaelf64.rst#5712dynamic-relocations
    //
    // For document about RISC-V relocation, see
    // https://github.com/riscv-non-isa/riscv-elf-psabi-doc/blob/master/riscv-elf.adoc#relocations
    //
    // GBL's usage of ELF is restricted. We only implement relocations that we expect to see.
    if (reloc_type == R_RISCV_RELATIVE) {
      // This is the most common type of relocation. For position independent executable,
      // symbol address is typically the relative offset to program start. Relocated absolute
      // address is obtained by adding the address the program is loaded to.
      *addr = program_base + addend;
    } else {
      RELOCATION_PRINTF("Unhandled relocation type: %lx\n", reloc_type);
      RELOCATION_ASSERT(false);
    }
  }
}

// Get the entry with the given tag from section `.dynamic`.
const Elf64_Dyn* GetDynamicEntry(Elf64_Sxword tag, uintptr_t dynamic_section) {
  const Elf64_Dyn* dynamic_section_table = reinterpret_cast<const Elf64_Dyn*>(dynamic_section);
  for (size_t i = 0; dynamic_section_table[i].d_tag != DT_NULL; i++) {
    if (dynamic_section_table[i].d_tag == tag) {
      return &dynamic_section_table[i];
    }
  }
  return nullptr;
}

// Search for RELA type relocation table from the .dynamic section and apply relocation fix up if
// there is one.
void ApplyRelaRelocation(uintptr_t program_base, uintptr_t dynamic_section,
                         const Elf64_Sym* symtab) {
  const Elf64_Dyn* table = GetDynamicEntry(DT_RELA, dynamic_section);
  if (!table) {
    return;
  }
  const Elf64_Dyn* table_size_entry = GetDynamicEntry(DT_RELASZ, dynamic_section);
  RELOCATION_ASSERT(table_size_entry);
  FixUpRelxTable<Elf64_Rela>(program_base, symtab, table->d_un.d_ptr + program_base,
                             table_size_entry->d_un.d_val);
}

// Search for REL type relocation table from the .dynamic section and apply relocation fix up if
// there is one.
void ApplyRelRelocation(uintptr_t program_base, uintptr_t dynamic_section,
                        const Elf64_Sym* symtab) {
  const Elf64_Dyn* table = GetDynamicEntry(DT_REL, dynamic_section);
  if (!table) {
    return;
  }
  const Elf64_Dyn* table_size_entry = GetDynamicEntry(DT_RELSZ, dynamic_section);
  RELOCATION_ASSERT(table_size_entry);
  FixUpRelxTable<Elf64_Rel>(program_base, symtab, table->d_un.d_ptr + program_base,
                            table_size_entry->d_un.d_val);
}
}  // namespace

extern "C" void ApplyRelocation(uintptr_t program_base, uintptr_t dynamic_section) {
  // Get the dynamic symbol table. Some relocation calculation may require it.
  const Elf64_Dyn* dynsym = GetDynamicEntry(DT_SYMTAB, dynamic_section);
  RELOCATION_ASSERT(dynsym);
  const Elf64_Sym* symtab = (const Elf64_Sym*)(dynsym->d_un.d_ptr + program_base);

  // We shouldn't see RELR relocation unless `-Wl,--pack-dyn-relocs=relr` is used.
  RELOCATION_ASSERT(GetDynamicEntry(DT_RELR, dynamic_section) == nullptr);
  // We shouldn't see PLT relocation unless we are loading a shared library.
  RELOCATION_ASSERT(GetDynamicEntry(DT_JMPREL, dynamic_section) == nullptr);

  ApplyRelRelocation(program_base, dynamic_section, symtab);
  ApplyRelaRelocation(program_base, dynamic_section, symtab);
}
