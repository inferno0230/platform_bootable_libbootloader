#!/usr/bin/env python3
#
# Copyright (C) 2023 The Android Open Source Project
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
"""Generate a gpt disk for test use

Example:

The following command creates a 16mb disk file gpt.bin with two partitions:
a 4096KB "boot_a" and a 8192KB "boot_b"

    gen_gpt_disk.py ./gpt.bin 16M
        --partition "boot_a,4096K" \
        --partition "boot_b,8192K"

Creates 
"""

import argparse
import pathlib
import shutil
import sys
import subprocess
import tempfile

CGPT_TOOL = "cgpt"
GPT_BLOCK_SIZE = 512


def parse_args():
    parser = argparse.ArgumentParser()
    parser.add_argument('out', help="output file")
    parser.add_argument(
        'disk_size', type=str, help="disk size of the image in KB")
    parser.add_argument(
        "--partition",
        type=str,
        action='append',
        help="specifies a partition. Format should be"
        "--partition=<part name>,<size in KB>")
    return parser.parse_args()

def parse_size_str(size_str: str) -> int:
    size_str = size_str.lower()
    if size_str.endswith("m"):
        return int(size_str[:-1]) * 1024 * 1024
    if size_str.endswith("k"):
        return int(size_str[:-1]) * 1024
    return int(size_str) * 1024

def main() -> int:
    args = parse_args()
    with tempfile.TemporaryDirectory() as temp_dir:
        temp_disk = pathlib.Path(temp_dir) / "temp_disk"

        disk_size = parse_size_str(args.disk_size)
        temp_disk.write_bytes(disk_size * b'\x00')

        part_start = 34 * GPT_BLOCK_SIZE  # MBR + GPT header + entries
        partition_info = []
        sgdisk_command = [
            "sgdisk",
            str(temp_disk), "--clear", "--set-alignment", "1"
        ]
        for i, part in enumerate(args.partition, start=1):
            name, size = part.split(',')
            if not size:
                raise ValueError("Must provide a size")
            size = parse_size_str(size)

            sgdisk_command += [
                "--new",
                f"{i}:{part_start // GPT_BLOCK_SIZE}:{(part_start + size) // GPT_BLOCK_SIZE - 1}"
            ]
            sgdisk_command += ["--change-name", f"{i}:{name}"]
            part_start += size

        res = subprocess.run(sgdisk_command, check=True, text=True)

        out_path = pathlib.Path(args.out)
        shutil.copy(temp_disk, out_path)
    return 0


if __name__ == '__main__':
    sys.exit(main())
