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

#include <assert.h>
#include <stdint.h>
#include <stddef.h>
#include <string.h>

#include <memory>
#include <fstream>
#include <optional>
#include <vector>

#include "libelf/elf.h"
#include "elf/relocation.h"

namespace {
std::vector<char> ReadFile(const std::string &file_name) {
    std::ifstream elf_file(file_name, std::ios::binary | std::ios::ate);
    std::streamsize file_size = elf_file.tellg();
    elf_file.seekg(0, std::ios::beg);

    std::vector<char> ret(file_size);
    elf_file.read(ret.data(), file_size);
    return ret;
}
}

namespace gbl {
namespace elf {
void ArchSerialPuts(const char *msg) { fprintf(stderr, "%s", msg); }
void ArchPanics() { exit(1); }
} // namespace elf
} // namespace gbl


#define ASSERT(cond) {\
if (!(cond)) {\
    fprintf(stderr, "%s:%d. Assert failed \"(%s)\"\n", __FILE__, __LINE__, #cond);\
    exit(1);\
}\  
}

// Simulate an ELF relocation processs using GBL relocation library. Failed if the
// ELF contains relocation types that we don't expect.
int main(int argc, char *argv[]) {
    if (argc != 3) {
        return 0;
    }

    std::vector<char> elf_file = ReadFile(argv[1]);
    std::vector<char> bin_file = ReadFile(argv[2]);

    Elf64_Ehdr elf_header;
    ASSERT(elf_file.size() >= sizeof(elf_header));
    memcpy(&elf_header, elf_file.data(), sizeof(elf_header));
    
    // Iterate all program headers and find out the address for dynamic section
    const char *program_hdr_start = elf_file.data() + elf_header.e_phoff;    
    std::optional<uint64_t> dynamic_section = std::nullopt;
    for (size_t i = 0; i < elf_header.e_phnum; i++) {        
        const char *header_start = program_hdr_start + i * sizeof(Elf64_Phdr);        
        Elf64_Phdr elf_program_header;
        ASSERT(header_start + sizeof(elf_program_header) - elf_file.data() <= elf_file.size());        
        memcpy(&elf_program_header, header_start, sizeof(elf_program_header));
        if (elf_program_header.p_type == PT_DYNAMIC) {
            // Store the physical address
            dynamic_section = elf_program_header.p_paddr;
            break;
        }
    }

    // Dynamic section not found.
    if (!dynamic_section) {
        return 1;
    }

    ASSERT(bin_file.size() >= *dynamic_section);
    ApplyRelocation(reinterpret_cast<uintptr_t>(bin_file.data()),
                    reinterpret_cast<uintptr_t>(bin_file.data() + *dynamic_section));
    return 0;
}