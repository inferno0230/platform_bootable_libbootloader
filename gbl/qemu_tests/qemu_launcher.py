#!/usr/bin/env python3
#
# Copyright (C) 2025 The Android Open Source Project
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
"""QEMU Test"""

import argparse
import gzip
import multiprocessing
import os
import pathlib
import random
import re
import shutil
import subprocess
import tempfile
import sys

def parse_args() -> argparse.Namespace:
  parser = argparse.ArgumentParser(
      description=__doc__,
      formatter_class=argparse.RawDescriptionHelpFormatter,
  )

  parser.add_argument("efi", help="Path to the EFI application")
  parser.add_argument("--bios", help="Path to the BIOS (UEFI firmware)", default="/usr/share/AAVMF/AAVMF_CODE.fd")
  parser.add_argument("--qemu", help="Path to the QEMU binary", default="qemu-system-aarch64")
  parser.add_argument("--vhost-device-vsock", help="Path to the vhost-device-vsock binary")
  parser.add_argument("--timeout", type=int, help="timeout in seconds", default="20")
  parser.add_argument("--log_output", help="Output path for serial log")

  return parser.parse_args()


def launch_qemu(qemu, efi, bios, timeout, log_output):
  with tempfile.TemporaryDirectory() as test_dir:
    env = os.environ.copy()
    env["TMPDIR"] = test_dir
    env["TEMP"] = test_dir
    env["TMP"] = test_dir
    test_dir = pathlib.Path(test_dir)
    esp_part_dir = test_dir / "esp" / "EFI" / "BOOT"
    esp_part_dir.mkdir(parents=True, exist_ok=True)
    print(efi)
    shutil.copyfile(efi, esp_part_dir / "bootaa64.efi")
    qemu = os.path.realpath(qemu)
    bios = os.path.realpath(bios)
    try:
      subprocess.run(["ls", "-lh", "/usr/lib/u-boot/qemu_arm64/u-boot.bin"])
      subprocess.run(["ls", "-lh", bios])
      subprocess.run(["ls", "-lh", qemu])
      subprocess.run(["ldd", qemu])
      subprocess.run(
          [
              qemu,
              "-nographic",
              "-machine",
              "virt",
              "-m",
              "256M",
              "-cpu",
              #"max",
              "cortex-a57",
              "-bios",
              bios,
              #"-drive",
              #"format=raw,file=fat:rw:esp",
              "-kernel",
              os.path.realpath(efi),
              "-semihosting",
              # "-chardev socket,id=char0,path=/tmp/vhost4.socket",
              # "-device vhost-user-vsock-pci,chardev=char0",
              "-device",
              "vhost-vsock-pci,guest-cid=3",
              "-serial", "chardev:console",
              "-monitor", "chardev:console",
              "-semihosting-config", "chardev=console",
              "-chardev", f"socket,id=console,path=con_in.sock,server=on,wait=off,mux=on,logfile=console.log",
          ],
          timeout=timeout,
          check=True,
          stderr=subprocess.STDOUT,
          cwd = test_dir,
          env = env,
      )
    except subprocess.TimeoutExpired:
      print("QEMU timeout")
    if log_output:
      shutil.copyfile(test_dir / "console.log", log_output)
      print((test_dir / "console.log").read_text())

if __name__ == "__main__":
  args = parse_args()

  launch_qemu(args.qemu, args.efi, args.bios, args.timeout, args.log_output)
  sys.exit(12345)
