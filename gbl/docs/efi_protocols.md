# GBL UEFI Protocols

This document lists every UEFI protocol that GBL may potentially use, and
describes the use case with any requirements.

## Upstream Protocols

These protocols are taken from an external source, typically the UEFI spec.

### EFI_BLOCK_IO_PROTOCOL

- [`EFI_BLOCK_IO_PROTOCOL`][efi_block_io_protocol]
- required

Used to read the GPT, load images from disk, and write data back to disk in e.g.
in fastboot.

This is required even if the Block I/O 2 Protocol is provided, as some use cases
might want to use this simpler API.

### EFI_BLOCK_IO2_PROTOCOL

- [`EFI_BLOCK_IO2_PROTOCOL`][efi_block_io2_protocol]
- optional: enables performance optimizations.

If provided, GBL may use this protocol instead of the Block I/O Protocol as a
performance optimization; for example during fastboot flashing it may flash to
disk while concurrently receiving the next image over USB.

### EFI_ERASE_BLOCK_PROTOCOL

- [`EFI_ERASE_BLOCK_PROTOCOL`][efi_erase_block_protocol]
- optional: enables block IO specific erase.

If provided, GBL may use this protocol when erasing data on a block device
instead of writing zeroes.

### EFI_DEVICE_PATH_PROTOCOL

- [`EFI_DEVICE_PATH_PROTOCOL`][efi_device_path_protocol]
- optional: enables logging the image path on GBL start

Used for logging the GBL image path to the console on load. This can be useful
as a "Hello world" proof-of-concept that GBL is running and can interact with
the UEFI protocols.

This logging requires all three of:

- Device Path Protocol
- Device Path to Text Protocol
- Loaded Image Protocol

### EFI_DEVICE_PATH_TO_TEXT_PROTOCOL

- [`EFI_DEVICE_PATH_TO_TEXT_PROTOCOL`][efi_device_path_to_text_protocol]
- optional: enables logging the image path on GBL start

Used for logging the GBL image path to the console on load. This can be useful
as a "Hello world" proof-of-concept that GBL is running and can interact with
the UEFI protocols.

This logging requires all three of:

- Device Path Protocol
- Device Path to Text Protocol
- Loaded Image Protocol

### EFI_LOADED_IMAGE_PROTOCOL

- [`EFI_LOADED_IMAGE_PROTOCOL`][efi_loaded_image_protocol]
- optional: enables logging the image path on GBL start

Used for logging the GBL image path to the console on load. This can be useful
as a "Hello world" proof-of-concept that GBL is running and can interact with
the UEFI protocols.

This logging requires all three of:

- Device Path Protocol
- Device Path to Text Protocol
- Loaded Image Protocol

### EFI_SERVICE_BINDING_PROTOCOL

- [`EFI_SERVICE_BINDING_PROTOCOL`][efi_service_binding_protocol]
- optional: used to create bound handles for certain protocols.

The EFI_SERVICE_BINDING_PROTOCOL provides functionality to create and destroy
child handles with new protocols installed on them.

Note: the EFI_SERVICE_BINDING_PROTOCOL does not have its own GUID. Drivers for
protocols that are opened by service binding define GUIDs for a protocol that
has the same structural interface as the EFI_SERVICE_BINDING_PROTOCOL. Once the
corresponding EFI_SERVICE_BINDING_PROTOCOL has been opened, a call to
`CreateChild()` will generate a handle bound to the desired protocol.

### EFI_HASH2_PROTOCOL

- [`EFI_HASH2_PROTOCOL`][efi_hash2_protocol]
- optional: enables optimized, incremental cryptographic hash algorithms

Used as part of AVB signature checking. Implementations can use device specific
extensions to accelerate cryptographic hash functions. If not present GBL will
use hash implementations provided by BoringSSL.

Note: handles are bound to the EFI_HASH2_PROTOCOL via the
EFI_SERVICE_BINDING_PROTOCOL. See the documentation for EFI_HASH2_PROTOCOL and
EFI_SERVICE_BINDING_PROTOCOL for more information.

### Memory Allocation Services

- [Memory allocation services][efi_memory_allocation_services]
- all required

Used by libavb for image verification.

Dynamic memory allocation can be minimized, but not completely eliminated, by
providing preallocated image buffers via the [GBL Boot Memory
Protocol][gbl_efi_boot_memory_protocol].

### RISCV_EFI_BOOT_PROTOCOL

- [`RISCV_EFI_BOOT_PROTOCOL`][riscv_efi_boot_protocol]
- required for RISC-V targets

Used to query the boot hart ID which is required to pass to the kernel.

### EFI_SIMPLE_NETWORK_PROTOCOL

- [`EFI_SIMPLE_NETWORK_PROTOCOL`][efi_simple_network_protocol]
- optional: enables fastboot over TCP

Used to provide fastboot over TCP. This can be enabled by itself, or in addition
to fastboot over USB.

Currently if this protocol is available GBL will always start fastboot over TCP,
but in the future this functionality will be restricted to dev builds only.
Production devices should not expose fastboot over TCP.

GBL only uses the Simple Network Protocol, and will not use higher-level
protocols such as the TCP4/6 Protocols even if they are available.

### EFI_SIMPLE_TEXT_INPUT_PROTOCOL

- [`EFI_SIMPLE_TEXT_INPUT_PROTOCOL`][efi_simple_text_input_protocol]
- optional: enables the 'f' key to enter fastboot

This is currently used to look for the 'f' key on the serial line during boot,
which will trigger GBL to enter fastboot mode. If not provided, GBL will skip
this check.

We plan to remove this and instead use a more general protocol to allow devices
to specify their own custom fastboot triggers.

### EFI_SIMPLE_TEXT_OUTPUT_PROTOCOL

- [`EFI_SIMPLE_TEXT_OUTPUT_PROTOCOL`][efi_simple_text_output_protocol]
- required, but can be no-op

Used for logging and debugging. Implementations must provide this protocol, but
the functions may be no-ops.

### EFI_TIMESTAMP_PROTOCOL

- [`EFI_TIMESTAMP_PROTOCOL`][efi_timestamp_protocol]
- optional. Enable performance analysis.

### EFI_RNG_PROTOCOL

- [`EFI_RNG_PROTOCOL`][efi_rng_protocol]
- required: enables dynamic stack canary values and configures KASLR and
  bootloader entropy

GBL uses the EFI_RNG_PROTOCOL to set a new random value for the global stack
canary, and to propagate the `kaslr-seed` and `rng-seed` FDT properties to
initialize HLOS entropy.

For development builds, the RNG protocol is technically optional: if the
protocol is absent a random but static value will be used instead to initialize
the global stack canary value. The `kaslr-seed` and `rng-seed` FDT properties
will not be propagated.

## Community Protocols

Protocols defined by a community and used across the ecosystem, but not
officially part of the UEFI specification. None of these protocols are required.

### EFI_DT_FIXUP_PROTOCOL

- original [proposal][dt_fixup_proposal]
- [u-boot][u_boot_dt_fixup]
- optional: allows FW to modify the final device tree

This protocol allows the firmware (FW) to inspect the final device tree and
apply necessary fixups.

Proposed to be used by FW to inspect and update device tree including Kernel
command line. GBL will validate the applied changes and prevent booting if any
of the security limitations (listed below) are violated. Error details will be
reported through the UEFI log.

TODO (b/353272981): Add limitations

## GBL Custom Protocols

These protocols are defined by GBL to provide specific functionality that is not
available elsewhere.

The majority of these custom protocols aren't required, with the intention that
dev boards that support a typical set of UEFI protocols should be able to use
GBL with minimal firmware modifications and still get some basic booting
functionality.

However, without these protocols GBL will be missing key features such as USB
fastboot and verified boot, so production targets and more full-featured dev
boards will need to implement them.

### GBL Custom Protocol Revisions

All GBL custom protocols have an unsigned 64 bit revision as their first field.
The semantics of the field are explained by the following macros:

```c
#define GBL_PROTOCOL_MAJOR_REV(x) (((x) >> 16 ) & 0xFFFF)
#define GBL_PROTOCOL_MINOR_REV(x) ((x) & 0xFFFF)

#define GBL_PROTOCOL_REVISION(major, minor) ((((major) & 0xFFFF) << 16) | ((minor) & 0xFFFF))
```

The minor revision is the 2 least significant bytes, and the major revision is
the second 2 least significant bytes.

Note: While the revision field is 64 bits wide, only the least significant 32
bits are used to define the major and minor version. The most significant 32
bits are reserved for future use.

Note: Major revisions of `0` indicate that the protocol is not yet stable, and
backwards compatibility is not guaranteed.

Note: A major revision of `0` and a minor revision of `256+` (`0x00000100+`)
indicate that the protocol is in a pre-frozen state. While backward
compatibility is guaranteed across all pre-release revisions, a final breaking
change may occur upon the official `1.0` release to finalize the specification.

### GBL_EFI_FASTBOOT_PROTOCOL

- [`GBL_EFI_FASTBOOT_PROTOCOL`][gbl_efi_fastboot_protocol]
- optional: enables custom fastboot functionality.

Used to provide an interface for

- Custom variables
- OEM commands
- Device lock/unlock controls
- Lock-contingent partition permission information
- User data erasure

### GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL

- [`GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL`][gbl_efi_fastboot_transport_protocol]
- optional: enables fastboot over platform defined channels such as USB.

This can be enabled by itself, or in addition to fastboot over TCP.

### GBL_EFI_OS_CONFIGURATION_PROTOCOL

- [`GBL_EFI_OS_CONFIGURATION_PROTOCOL`][gbl_efi_os_configuration_protocol]
- optional: enables runtime fixups of OS data

Used for device tree selection and bootconfig fixup. If not provided, the data
from boot partitions will be used without FW-specific modifications.

### GBL_EFI_BOOT_CONTROL_PROTOCOL

- [`GBL_EFI_BOOT_CONTROL_PROTOCOL`][gbl_efi_boot_control_protocol]
- required: enables A/B slotted booting and boot mode selection

Used to read and write A/B slot metadata.

All components that interact with A/B slot metadata must use the same format.
Typically these components are:

1. The UEFI firmware selecting which GBL slot to load
2. GBL selecting which OS slot to load
3. The OS update engine updating the metadata when a new version is downloaded

This protocol allows the device to implement its own A/B metadata format while
still allowing GBL to implement the boot flow logic.

### GBL_EFI_BOOT_MEMORY_PROTOCOL

- [`GBL_EFI_BOOT_MEMORY_PROTOCOL`][gbl_efi_boot_memory_protocol]
- Optional: Provides reserved buffers for loading/preloaded partition image,
  assembling finalized kernel, ramdisk, fdt, pvmfw image and downloading in
  fastboot.

### GBL_EFI_AVB_PROTOCOL

- [`GBL_EFI_AVB_PROTOCOL`][gbl_efi_avb_protocol]
- required for production devices: enables AVB-related firmware callbacks.

This protocol delegates some of AVB-related logic to the firmware, including
tasks such as verifying public keys, handling verification results, and managing
the device’s secure state (e.g., ROT, lock state, rollback indexes, etc.).

### GBL_EFI_AVF_PROTOCOL

- [`GBL_EFI_AVF_PROTOCOL`][gbl_efi_avf_protocol]
- optional: enables AVF-related firmware callbacks.

This protocol delegates AVF-related logic to the firmware to ensure the
integrity of pVMs running under the Android Virtualization Framework.

### GBL_EFI_DEBUG_PROTOCOL

- [`GBL_EFI_DEBUG_PROTOCOL`][gbl_efi_debug_protocol]
- optional: callbacks to facilitate debugging.

This protocol provides a callback for GBL to indicate that a fatal error has
occurred and gives the firmware an opportunity to save state internally before
GBL attempts to reset the system.

[efi_block_io_protocol]:
  https://uefi.org/specs/UEFI/2.10/13_Protocols_Media_Access.html#efi-block-io-protocol
[efi_block_io2_protocol]:
  https://uefi.org/specs/UEFI/2.10/13_Protocols_Media_Access.html#block-i-o-2-protocol
[efi_erase_block_protocol]:
  https://uefi.org/specs/UEFI/2.10/13_Protocols_Media_Access.html#erase-block-protocol
[efi_device_path_protocol]:
  https://uefi.org/specs/UEFI/2.10/10_Protocols_Device_Path_Protocol.html#efi-device-path-protocol
[efi_device_path_to_text_protocol]:
  https://uefi.org/specs/UEFI/2.10/10_Protocols_Device_Path_Protocol.html#device-path-to-text-protocol
[efi_loaded_image_protocol]:
  https://uefi.org/specs/UEFI/2.10/09_Protocols_EFI_Loaded_Image.html#efi-loaded-image-protocol
[efi_service_binding_protocol]:
  https://uefi.org/specs/UEFI/2.11/11_Protocols_UEFI_Driver_Model.html#efi-service-binding-protocol
[efi_hash2_protocol]:
  https://uefi.org/specs/UEFI/2.11/37_Secure_Technologies.html#efi-hash2-protocol
[efi_memory_allocation_services]:
  https://uefi.org/specs/UEFI/2.10/07_Services_Boot_Services.html#memory-allocation-services
[riscv_efi_boot_protocol]:
  https://github.com/riscv-non-isa/riscv-uefi/blob/main/boot_protocol.adoc
[efi_simple_network_protocol]:
  https://uefi.org/specs/UEFI/2.10/24_Network_Protocols_SNP_PXE_BIS.html#simple-network-protocol
[efi_simple_text_input_protocol]:
  https://uefi.org/specs/UEFI/2.10/12_Protocols_Console_Support.html#simple-text-input-protocol
[efi_simple_text_output_protocol]:
  https://uefi.org/specs/UEFI/2.10/12_Protocols_Console_Support.html#simple-text-output-protocol
[efi_timestamp_protocol]:
  https://uefi.org/specs/UEFI/2.10/39_Micellaneous_Protocols.html?highlight=timestamp#efi-timestampprotocol-micellaneous-protocols
[efi_rng_protocol]:
  https://uefi.org/specs/UEFI/2.11/37_Secure_Technologies.html#random-number-generator-protocol
[dt_fixup_proposal]: https://github.com/U-Boot-EFI/EFI_DT_FIXUP_PROTOCOL
[u_boot_dt_fixup]:
  https://github.com/u-boot/u-boot/blob/master/include/efi_dt_fixup.h
[gbl_efi_fastboot_protocol]: ./gbl_efi_fastboot_protocol.md
[gbl_efi_fastboot_transport_protocol]: ./gbl_efi_fastboot_transport_protocol.md
[gbl_efi_os_configuration_protocol]: ./gbl_efi_os_configuration_protocol.md
[gbl_efi_boot_control_protocol]: ./gbl_efi_boot_control_protocol.md
[gbl_efi_boot_memory_protocol]: ./gbl_efi_boot_memory_protocol.md
[gbl_efi_avb_protocol]: ./gbl_efi_avb_protocol.md
[gbl_efi_avf_protocol]: ./gbl_efi_avf_protocol.md
[gbl_efi_debug_protocol]: ./gbl_efi_debug_protocol.md
