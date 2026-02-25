# GBL Documentation

This directory contains documentation for the Generic Bootloader (GBL).

## Table of Contents

### General Documentation

- [UEFI Protocols Overview][efi_protocols]: Lists the UEFI protocols used by
  GBL.
- [A/B Boot Flow][gbl_ab_boot_flow]: Explains GBL's A/B boot logic.
- [Buffer Usage][gbl_buffer_usage]: Discusses memory buffer management.
- [Fastboot][gbl_fastboot]: Describes GBL's Fastboot implementation.
- [FIT Image Handling][gbl_fit]: Details how FIT images are processed.
- [Partition Management][partitions]: Details how GBL handles disk partitions.

### EFI Protocols

- [Android Verified Boot Protocol][gbl_efi_avb_protocol]
- [AVF Protocol][gbl_efi_avf_protocol]
- [Boot Control Protocol][gbl_efi_boot_control_protocol]
- [Boot Memory Protocol][gbl_efi_boot_memory_protocol]
- [Debug Protocol][gbl_efi_debug_protocol]
- [Fastboot Protocol][gbl_efi_fastboot_protocol]
- [Fastboot Transport Protocol][gbl_efi_fastboot_transport_protocol]
- [OS Configuration Protocol][gbl_efi_os_configuration_protocol]

## Formatting

GBL documentation uses [Prettier][prettier] to ensure consistent formatting
across GBL source and documentation files.

[efi_protocols]: ./efi_protocols.md
[gbl_ab_boot_flow]: ./gbl_ab_boot_flow.md
[gbl_buffer_usage]: ./gbl_buffer_usage.md
[gbl_fastboot]: ./gbl_fastboot.md
[gbl_fit]: ./gbl_fit.md
[partitions]: ./partitions.md
[gbl_efi_avb_protocol]: ./gbl_efi_avb_protocol.md
[gbl_efi_avf_protocol]: ./gbl_efi_avf_protocol.md
[gbl_efi_boot_control_protocol]: ./gbl_efi_boot_control_protocol.md
[gbl_efi_boot_memory_protocol]: ./gbl_efi_boot_memory_protocol.md
[gbl_efi_debug_protocol]: ./gbl_efi_debug_protocol.md
[gbl_efi_fastboot_protocol]: ./gbl_efi_fastboot_protocol.md
[gbl_efi_fastboot_transport_protocol]: ./gbl_efi_fastboot_transport_protocol.md
[gbl_efi_os_configuration_protocol]: ./gbl_efi_os_configuration_protocol.md
[prettier]: https://prettier.io/
