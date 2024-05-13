# Generic Bootloader Library

This directory hosts the Generic Bootloader Library project. A Bazel
workspace is setup for building the library as well as an EFI executable that
can be loaded directly from the firmware.

## Build

The GBL project are intended to be built from the
[Android UEFI Manifest](https://android.googlesource.com/kernel/manifest/+/refs/heads/uefi-gbl-mainline/default.xml)
checkout.

To build the EFI application:

```
./tools/bazel run //bootable/libbootloader:gbl_efi_dist --extra_toolchains=@gbl//toolchain:all
```
The above builds the EFI application for all of `x86_64`, `x86_32`, `aarch64`
and `riscv64` platforms.

To run the set of unit tests:

```
./tools/bazel test @gbl//tests --extra_toolchains=@gbl//toolchain:all
```

## Run the EFI application

### Boot Android on Cuttlefish

If you have a main AOSP checkout and is setup to run
[Cuttlefish](https://source.android.com/docs/setup/create/cuttlefish), you can
run the EFI image directly with:

```
launch_cvd --android_efi_loader=<path to the EFI image> ...
```

The above uses the same setting as a normal `launch_cvd` run, except that
insted of booting Android directly, the emulator first hands off to the EFI
application, which will take over booting android.

Note: For x86 platform, use the EFI image built for `x86_32`.

### Boot Fuchsia on Vim3

Booting Fuchsia on a Vim3 development board is supported. To run the
application:

1. Complete all
[bootstrap steps](https://fuchsia.dev/fuchsia-src/development/hardware/khadas-vim3?hl=en)
to setup Vim3 as a Fuchsia device.
2. Reboot the device into fastboot mode.
3. Run fastboot command:
```
fastboot stage <path to the EFI binary> && fastboot oem run-staged-efi
```

### Run on standalone QEMU

If you want to test the EFI image directly on QEMU with your custom
configurations:

1. Install EDK, QEMU and u-boot prebuilts

   ```
   sudo apt-get install qemu-system ovmf u-boot-qemu
   ```

1. Depending on the target achitecture you want to run:

   For `x86_64`:
   ```
   mkdir -p /tmp/esp/EFI/BOOT && \
   cp <path to EFI image> /tmp/esp/EFI/BOOT/bootx64.efi && \
   qemu-system-x86_64 -nographic \
       -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE.fd \
       -drive format=raw,file=fat:rw:/tmp/esp
   ```

   For `aarch64`:
   ```
   mkdir -p /tmp/esp/EFI/BOOT && \
   cp <path to EFI image> /tmp/esp/EFI/BOOT/bootaa64.efi && \
   qemu-system-aarch64 -nographic -machine virt -m 1G -cpu cortex-a57 \
       -drive if=pflash,format=raw,readonly=on,file=/usr/share/AAVMF/AAVMF_CODE.fd \
       -drive format=raw,file=fat:rw:/tmp/esp
   ```

   For `riscv64`:
   ```
   mkdir -p /tmp/esp/EFI/BOOT && \
   cp <path to EFI image> /tmp/esp/EFI/BOOT/bootriscv64.efi && \
   qemu-system-riscv64 -nographic -machine virt -m 256M \
       -bios /usr/lib/u-boot/qemu-riscv64/u-boot.bin \
       -drive format=raw,file=fat:rw:/tmp/esp,id=blk0 \
       -device virtio-blk-device,drive=blk0
   ```

## EFI Protocols

The EFI application of GBL requires certain EFI protocols in order to boot,
and can require other protocols for certain targets or to enable optional functionality.

### Required Protocols

#### BlockIoProtocol

The BlockIo protocol is required for loading system images from disk.
If a target supports Fastboot mode, it is also used for writing images to disk.

#### SimpleTextOutputProtocol

The SimpleTextOutput protocol is used for logging and the text-based interface of Fastboot.
On systems where there is no output functionality, this can be implemented as a series of no-op functions.

### Conditionally Required Protocols

#### RiscvBootProtocol

Determines the boot hart ID which is then passed to the kernel.
Only required for RISC-V targets.

### Optional Protocols

#### AndroidBootProtocol

TODO

#### DevicePathProtocol

The DevicePath protocol is a variable length binary structure made of variable length Device Path nodes.
A handle representing a hardware resource is mapped to the protocol and provides specific data
about that resource.

If all three of DevicePath protocol, DevicePathToText protocol, and LoadedImage protocol
are all present, the GBL image path is logged to the console on load.

This is a useful proof of concept for development to demonstrate that GBL is running
and can interact with the UEFI environment.

#### DevicePathToTextProtocol

The DevicePathToText protocol converts device paths and nodes to text.

#### LoadedImageProtocol

The LoadedImage protocol can be used on the handle of an image to provide information about that image,
including its device handle and device path protocol.

#### SimpleNetworkProtocol

If present, the SimpleNetwork protocol is used to provide Fastboot over TCP.
No other EFI protocols are required: GBL uses smoltcp to provide a TCP endpoint.

Note: for security reasons, Fastboot over TCP is only available in dev builds.

#### SimpleTextInputProtocol

If present, the SimpleTextInput protocol can be used to prompt for keyboard input
in order to trigger Fastboot mode. It can also be used for building interactive
text based interfaces to direct the boot or configure the bootloader.
