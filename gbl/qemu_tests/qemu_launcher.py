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
import sys
import tempfile


def parse_args() -> argparse.Namespace:
  parser = argparse.ArgumentParser(
      description=__doc__,
      formatter_class=argparse.RawDescriptionHelpFormatter,
  )

  parser.add_argument("efi", help="Path to the EFI application")
  parser.add_argument(
      "--bios",
      help="Path to the BIOS (UEFI firmware)",
      default="/usr/share/AAVMF/AAVMF_CODE.fd",
  )
  parser.add_argument(
      "--qemu", help="Path to the QEMU binary", default="qemu-system-aarch64"
  )
  parser.add_argument(
      "--vhost-device-vsock", help="Path to the vhost-device-vsock binary"
  )
  parser.add_argument(
      "--timeout", type=int, help="timeout in seconds", default="20"
  )
  parser.add_argument("--log_output", help="Output path for serial log")

  return parser.parse_args()


def launch_qemu(qemu, efi, bios, timeout, log_output, args):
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
    vhost_device_vsock = os.path.realpath(args.vhost_device_vsock)
    socket_path = "vsock-guest.sock"
    uds_path = "vsock-host.sock"
    vhost_proc = subprocess.Popen(
        [
            vhost_device_vsock,
            "--vm",
            f"guest-cid=3,socket={socket_path},uds-path={uds_path}",
        ],
        stderr=subprocess.STDOUT,
        cwd=test_dir,
        env=env,
    )
    try:
      subprocess.run(["ls", "-lh", bios])
      subprocess.run(["ls", "-lh", qemu])
      subprocess.run(["ldd", qemu])

      cmd_args = [qemu, "-nographic", "-machine", "virt", "-cpu", "max"]
      cmd_args += ["-m", "256M"]  # 256mb is minimum requirement by edk2
      cmd_args += ["-bios", bios]
      # GBL EFI boot partition
      cmd_args += ["-drive", "format=raw,file=fat:rw:esp"]
      # userspace vsock interface
      cmd_args += ["-chardev", f"socket,id=char0,path={socket_path}"]
      cmd_args += ["-device", "vhost-user-vsock-pci,chardev=char0"]
      # Re-direct all serial log sources to a log file
      cmd_args += ["-serial", "chardev:console"]
      cmd_args += ["-monitor", "chardev:console"]
      cmd_args += ["-semihosting"]
      cmd_args += ["-semihosting-config", "chardev=console"]
      cmd_args += [
          "-chardev",
          f"socket,id=console,path=con_in.sock,server=on,wait=off,mux=on,logfile=console.log",
      ]
      subprocess.run(
          cmd_args,
          timeout=timeout,
          check=True,
          stderr=subprocess.STDOUT,
          cwd=test_dir,
          env=env,
      )
    except subprocess.TimeoutExpired:
      print("QEMU timeout")
    finally:
      vhost_proc.terminate()
      vhost_proc.wait()

    if log_output:
      shutil.copyfile(test_dir / "console.log", log_output)
      print((test_dir / "console.log").read_text())


if __name__ == "__main__":
  args = parse_args()

  launch_qemu(
      args.qemu, args.efi, args.bios, args.timeout, args.log_output, args
  )
  sys.exit(12345)
