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

import argparse
import os
import pathlib
import shutil
import sys
import subprocess

GBL_DIR = pathlib.Path(__file__).resolve().parents[3]

def parse_args():
    parser = argparse.ArgumentParser()

    parser.add_argument("clang", help="Path to clang compiler")
    parser.add_argument("bazel", help="Path to bazel executable")
    parser.add_argument(
        "--only",
        help="Build only for a specific target architecture",
        choices=["x86_64", "x86_32", "aarch64", "riscv64"])
    parser.add_argument("out", help="Output directory")    

    return parser.parse_args()

ARCH_TO_BAZEL_PLATFORM_CONFIG = {
    "x86_64": "gbl_uefi_x86_64",
    "x86_32": "gbl_uefi_x86_32",
    "aarch64": "gbl_uefi_aarch64",
    "riscv64": "gbl_elf_riscv64",
}

def main() -> int:
    args = parse_args()

    archs = ["x86_64", "x86_32", "aarch64", "riscv64"]    
    if args.only:
        archs = [ args.only ]

    os.makedirs(args.out, exist_ok=True)
    # Set LLVM clang path
    os.environ["GBL_LLVM_CLANG_PATH"] = args.clang
    # Re-generate dependencies for external rust crates.
    os.environ["CARGO_BAZEL_REPIN"] = "1"

    out_paths = []
    for arch in archs:   
        subprocess.run([
            args.bazel,
            "build",
            "@gbl//efi:gbl_efi",
            f"--platforms=@gbl//toolchain:{ARCH_TO_BAZEL_PLATFORM_CONFIG[arch]}",
            f"--cpu={arch}"
        ], cwd = str(GBL_DIR), check=True)
        out_path = pathlib.Path(args.out) / f"gbl_{arch}.efi"
        # Delete old image first. Otherwise if the image doesn't have write permission,
        # copy fails.
        out_path.unlink(missing_ok=True)
        shutil.copy(GBL_DIR / "bazel-bin" / "efi" / "gbl.efi", out_path)
        out_paths.append(out_path)

    for path in out_paths:
        print(f"Image output at {path}")

    return 0

if __name__ == "__main__":
    sys.exit(main())