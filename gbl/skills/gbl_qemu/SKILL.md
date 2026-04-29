---
name: gbl-qemu
description: Instructions for running GBL with QEMU and U-Boot on aarch64.
---

# Running GBL with QEMU and U-Boot

This skill provides instructions and command lines for running the Generic Bootloader (GBL) project on QEMU with U-Boot for the `aarch64` architecture.

## Prerequisites

### 1. Build GBL for aarch64

Build the GBL EFI application from the repository root:

```bash
cd bootable/libbootloader/gbl
./bazel.sh run //bootable/libbootloader:gbl_efi_dist
```

The output binaries will be in `out/gbl_efi/` relative to the repo root.

### 2. Prepare the EFI System Partition (ESP) Image

Instead of using a directory, you can create a real FAT image file and inject the EFI binary into it using `mtools` (specifically `mmd` and `mcopy`).

```bash
# 1. Create a blank 32MB file
dd if=/dev/zero of=./esp.img bs=1M count=32

# 2. Format it as FAT (mkfs.fat should be in /usr/sbin)
mkfs.fat ./esp.img

# 3. Create the EFI/BOOT directory structure inside the image
mmd -i ./esp.img ::/EFI
mmd -i ./esp.img ::/EFI/BOOT

# 4. Copy the built GBL binary into the image
mcopy -i ./esp.img out/gbl_efi/gbl_aarch64_dev.efi ::/EFI/BOOT/bootaa64.efi
```

### 3. Create a GPT Disk with Android Partitions

You can use the provided script to create a GPT disk image with the necessary partitions (e.g., `boot`, `vendor_boot`, `misc`).

```bash
python3 bootable/libbootloader/gbl/tools/gen_gpt_disk.py ./android_disk.bin 512M \
    --partition "boot_a,64M," \
    --partition "boot_b,64M," \
    --partition "vendor_boot_a,64M," \
    --partition "vendor_boot_b,64M," \
    --partition "init_boot_a,32M," \
    --partition "init_boot_b,32M," \
    --partition "vbmeta_a,1M," \
    --partition "vbmeta_b,1M," \
    --partition "misc,1M,"
```
Note: You can replace the trailing comma in the `--partition` argument with a path to a file to initialize the partition with data (e.g., `boot_a,64M,path/to/boot.img`).


## Running with Prebuilt QEMU

The project includes prebuilt QEMU binaries in `prebuilts/vmm/qemu/x86_64-linux-gnu/bin/`.

### QEMU Command Line

Run this command from the repository root:

```bash
prebuilts/vmm/qemu/x86_64-linux-gnu/bin/qemu-system-aarch64 \
    -nographic \
    -machine virt \
    -cpu cortex-a57 \
    -m 1G \
    -smp 4 \
    -bios /path/to/your/u-boot.bin \
    -drive format=raw,file=./esp.img
```

### Optional: Include Android Partitions Disk
To include the generated Android partitions disk (or your own image):

```bash
prebuilts/vmm/qemu/x86_64-linux-gnu/bin/qemu-system-aarch64 \
    -nographic \
    -machine virt \
    -cpu cortex-a57 \
    -m 1G \
    -smp 4 \
    -bios /path/to/your/u-boot.bin \
    -drive format=raw,file=./esp.img \
    -drive format=raw,file=./android_disk.bin
```

## Environment Variables
If the prebuilt QEMU binary fails to run due to missing libraries, set `LD_LIBRARY_PATH` (relative to repo root):

```bash
export LD_LIBRARY_PATH=prebuilts/vmm/qemu/x86_64-linux-gnu/bin:$LD_LIBRARY_PATH
```

## Testing Slotless Boot (Dev Config Only)

To test the slotless boot feature (fallback enabled only in `gbl_dev` mode):

### 1. Use Developer Build
Ensure you use the developer build of the GBL binary: `out/gbl_efi/gbl_aarch64_dev.efi`.

### 2. Generate Slotless GPT Disk
Use `gen_gpt_disk.py` without slot suffixes in partition names:

```bash
python3 bootable/libbootloader/gbl/tools/gen_gpt_disk.py ./android_disk.bin 512M \
    --partition "boot,64M,/path/to/your/boot.img" \
    --partition "vendor_boot,64M,/path/to/your/vendor_boot.img" \
    --partition "init_boot,32M,/path/to/your/init_boot.img" \
    --partition "vbmeta,1M,/path/to/your/vbmeta.img" \
    --partition "misc,1M,"
```

### 3. Prepare ESP with Dev Binary
Copy the `dev` binary to the ESP image:

```bash
mcopy -i ./esp.img out/gbl_efi/gbl_aarch64_dev.efi ::/EFI/BOOT/bootaa64.efi
```

### 4. Run QEMU
Run QEMU with the slotless disk:

```bash
prebuilts/vmm/qemu/x86_64-linux-gnu/bin/qemu-system-aarch64 \
    -nographic \
    -machine virt \
    -cpu cortex-a57 \
    -m 1G \
    -smp 4 \
    -bios /path/to/your/u-boot.bin \
    -drive format=raw,file=./esp.img \
    -drive format=raw,file=./android_disk.bin
```
