#! /usr/bin/env bash
# Copyright (C) 2024  Google LLC
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.

# This file generates test binary files for sparse image flashing tests.

set -e

readonly SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" >/dev/null 2>&1 && pwd)"

# Fill a range in a file with a given byte value.
function fill() {
    off_kb=$1
    size_kb=$2
    octal=$(printf "%o\n" $3)
    file=$4
    dd if=/dev/zero bs=1024 count=$size_kb 2>/dev/null | tr '\000' "\\$octal" | \
        dd bs=1024 seek=$off_kb of=$file 2>/dev/null
}

# Fill a range in a file with random bytes.
function raw() {
    off_kb=$1
    size_kb=$2
    file=$3
    dd if=/dev/urandom bs=1024 count=$size_kb seek=$off_kb of=$file 2>/dev/null
}


RAW="${SCRIPT_DIR}/sparse_test_raw.bin"
SPARSE="${SCRIPT_DIR}/sparse_test.bin"
SPARSE_BLK1024="${SCRIPT_DIR}/sparse_test_blk1024.bin" # 1024 bytes block size
rm -f "${RAW}"
fill 0 4 0xff "${RAW}"      # 4k filled with 0xff
                            # 8k file hole (will become dont-care with the "-s" option)
raw 12 12 "${RAW}"          # 12k raw data
fill 24 8 0xff "${RAW}"     # 8k filled with 0x0ff
raw 32 12 "${RAW}"          # 12k raw data
fill 44 4 0xff "${RAW}"     # 4k filled with 0x0ff
fill 48 8 0x01 "${RAW}"     # 8k filled with 0x01
img2simg -s "${RAW}" "${SPARSE}"
img2simg -s "${RAW}" "${SPARSE_BLK1024}" 1024
