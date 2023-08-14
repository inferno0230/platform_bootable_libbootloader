# Generic Bootloader Library

This directory hosts sources for the generic bootloader library. A Bazel
workspace is setup for building the library as well as a EFI executable that
can be loaded directly from the firmware. To build the efi executable, run the
following:

1. Build for x86_64:
    ```
    STANDALONE_BAZEL=true \
    bazel build //efi:main \
        --platforms=//toolchain:gbl_uefi_x86_64 \
        --cpu=x86_64
    ```

    The above looks for system installed LLVM toolchain at `/usr/bin/clang++`
    by default. To use a different one for hermetic build, define environment
    variable `GBL_LLVM_CLANG_PATH=<path to clang++>` before running the command.

    To test on QEMU:
    ```
    mkdir -p /tmp/esp/EFI/BOOT
    cp bazel-bin/efi/main.efi /tmp/esp/EFI/BOOT/bootx64.efi
    qemu-system-x86_64 -nographic \
        -drive if=pflash,format=raw,readonly=on,file=/usr/share/OVMF/OVMF_CODE.fd \
        -drive format=raw,file=fat:rw:/tmp/esp
    ```

    (QEMU and OVMF prebuilts can be installed by
    "`sudo apt-get install qemu-system ovmf`")

1. Build for aarch64
    ```
    STANDALONE_BAZEL=true \
    bazel build //efi:main \
        --platforms=//toolchain:gbl_uefi_aarch64 \
        --cpu=aarch64
    ```

    To test on QEMU:
    ```
    mkdir -p /tmp/esp/EFI/BOOT
    cp bazel-bin/efi/main.efi /tmp/esp/EFI/BOOT/bootaa64.efi
    qemu-system-aarch64 -nographic -machine virt -m 1G -cpu cortex-a57 \
        -drive if=pflash,format=raw,readonly=on,file=/usr/share/AAVMF/AAVMF_CODE.fd \
        -drive format=raw,file=fat:rw:/tmp/esp
    ```
