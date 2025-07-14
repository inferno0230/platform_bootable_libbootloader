# GBL EFI Boot Memory Protocol

|||
| :--- | :--- |
| **Status** | Work in progress |
| **Created** | 2025-07-13 |

## GBL_EFI_BOOT_MEMORY_PROTOCOL

### Summary

This document describes the GBL Boot Memory protocol. The protocol allows UEFI
firmware to provde statically reserved buffers for bootloader to load images
from disks, assemble kernel/ramdisk/fdt images, and download data in fastboot
mode etc.

### GUID

```c
// {309f2874-ad59-4fd2-af5e-ce0f4ab401a6}
#define GBL_EFI_BOOT_MEMORY_PROTOCOL_GUID            \
  {                                                  \
    0x309f2874, 0xad59, 0x4fd2, {                    \
      0xaf, 0x5e, 0xce, 0x0f, 0x4a, 0xb4, 0x01, 0xa6 \
    }                                                \
  }
```

### Revision Number

```c
#define GBL_EFI_BOOT_MEMORY_PROTOCOL_REVISION 0x00010000
```

### Protocol Interface Structure

```c
typedef struct _GBL_EFI_BOOT_MEMORY_PROTOCOL {
  UINT64                        Revision;
  GBL_EFI_GET_IMAGE_BUFFER      GetImageBuffer;
  GBL_EFI_SYNC_IMAGE_BUFFER     SyncImageBuffer;
  GBL_EFI_GET_BOOT_BUFFER       GetBootBuffer;
} GBL_EFI_BOOT_MEMORY_PROTOCOL;
```

### Parameters

**Revision** \
The revision to which the GBL_EFI_BOOT_MEMORY_PROTOCOL adheres. All future
revisions must be backwards compatible. If a future version is not backwards
compatible, a different GUID must be used.

**GetImageBuffer** \
Get the reserved memory for loading a specific image. See
[`GBL_EFI_BOOT_MEMORY_PROTOCOL.GetImageBuffer()`](#gbl_efi_boot_memory_protocolgetimagebuffer).

**SyncImageBuffer** \
Notify firmware to inspect or update all reserved memories for return by
`GetImageBuffer()`
[`GBL_EFI_BOOT_MEMORY_PROTOCOL.SyncImageBuffer()`](#gbl_efi_boot_memory_protocolsyncimagebuffer).

**GetBootBuffer** \
Get the reserved memory for assembling different boot images. See
[`GBL_EFI_BOOT_MEMORY_PROTOCOL.GetBootBuffer()`](#gbl_efi_boot_memory_protocolgetbootbuffer).

## GBL_EFI_BOOT_MEMORY_PROTOCOL.GetImageBuffer()

### Summary

`GetImageBuffer()` gets the reserved buffer for loading a specific type of
image.

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI *GBL_EFI_GET_IMAGE_BUFFER) (
  IN GBL_EFI_BOOT_MEMORY_PROTOCOL *This,
  IN CONST CHAR                   *ImageType,
  IN UINTN                        ImageTypeLen,
  OUT UINTN                       *OutAddr,
  OUT UINTN                       *OutSize,
  OUT BOOL                        *IsPreloaded,
)
```

### Parameters

**This** \
A pointer to the
[`GBL_EFI_BOOT_MEMORY_PROTOCOL`](#gbl_efi_boot_memory_protocol) instance.

**ImageType** \
An ASCII string that identifies the type of image.

**ImageTypeLen** \
Length of `ImageType`.

**OutAddr** \
On exit, stores the address of the reserved memory.

**OutSize** \
On exit, stores the size of the reserved memory in number of bytes.

**IsPreloaded** \
On exit, stores whether the buffer contains preloaded data of the image.

### Description

The interface can be used by the firmware to provide designated memories for
the bootloader to read different types of images. The firmware can also
preload images to the memory and share it with the bootloader via this
interface. `IsPreloaded` should be set to true in this case.

Firmware must guarantee that the preloaded data is up-to-date when the API is
called and each image type is mapped to a unique reserved memory that remains
valid for read and write througout the lifetime of the caller app. It's up to
the caller to interpret and validate the content in the memory before use.

### Status Codes Returned

|||
| --- | --- |
| EFI_SUCCESS | Buffer provided successfully |
| EFI_NOT_FOUND | The platform does not have reserved memory for this image. |
| EFI_INVALID_PARAMETER | `This` is invalid or any of `ImageType`, `OutAddr`, `OutSize` and `IsPreloaded` is NULL. |

## GBL_EFI_BOOT_MEMORY_PROTOCOL.SyncImageBuffer()

### Summary

`SyncImageBuffer()` notifies the firmware to inspect or update memories for
return by `GetImageBuffer()`.

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI *GBL_EFI_SYNC_IMAGE_BUFFER) (
  IN GBL_EFI_BOOT_MEMORY_PROTOCOL *This,
)
```

### Parameters

**This** \
A pointer to the
[`GBL_EFI_BOOT_MEMORY_PROTOCOL`](#gbl_efi_boot_memory_protocol) instance.

### Description

Caller calls this interface to allow the firmware to inspect, update or move
the memories returned by `GetImageBuffer()`. Caller can call this API after
loading new images to the memories to notify the firmware to process it. It
can also use this API to manually schedule the firmware to update preloaded
data asynchronously for optimization. For the caller, all memories previously
obtained from `GetImageBuffer()` should not be considered valid anymore.


### Status Codes Returned

|||
| --- | --- |
| EFI_SUCCESS | Sync completed successfully |
| EFI_DEVICE_ERROR | An internal error occurred. |
| EFI_INVALID_PARAMETER | `This` is invalid. |

## GBL_EFI_BOOT_MEMORY_PROTOCOL.GetBootBuffer()

### Summary

`GetBootBuffer()` get the reserved buffers for bootloader to construct boot
images.

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI *GBL_EFI_GET_BOOT_BUFFER) (
  IN GBL_EFI_BOOT_MEMORY_PROTOCOL *This,
  IN GBL_EFI_BOOT_BUFFER_TYPE     *BootBufferType,
  OUT UINTN                       *OutAddr,
  OUT UINTN                       *OutSize,
)
```

### Parameters

**This** \
A pointer to the
[`GBL_EFI_BOOT_MEMORY_PROTOCOL`](#gbl_efi_boot_memory_protocol) instance.

**BootBufferType** \
A flag that identifies the type of boot buffer.

**OutAddr** \
On exit, stores the address of the reserved memory if one is available, or
NULL to indicate that caller can allocate any memory to use.

**OutSize** \
On exit, stores the size of the reserved memory if one is available, or the
recommended size of the memory for the caller to allocate.

### Description

The interface can be used by the firmware to provide designated memories for
the bootloader to assemble different boot images such as kernel, ramdisk, fdt
pvmfw etc, or download data in fastboot.

In some cases, the firmware may choose not to reserve a memory for a buffer
type but instead want the caller to allocate it at run time when it is needed.
In this case, `OutAddr` should be set to NULL and `OutSize` should be set to
the recommended allocation size. This is useful for buffer types such as
fastboot download buffer which is not always used and may cause unnecessary
resource waste if statically reserved.

### Related Definitions

#### GBL_EFI_BOOT_BUFFER_TYPE

```c
typedef
struct GBL_EFI_BOOT_BUFFER_TYPE {
  GENERAL_LOAD,
  KERNEL,
  RAMDISK,
  FDT,
  PVM_FW,
  FASTBOOT_DOWNLOAD,
} GBL_EFI_BOOT_BUFFER_TYPE;
```

**GENERAL_LOAD** \
General purpose load buffer. This is typically for cases where firmware
only want to provide a single piece of memory for the bootloader to load all of
kernel/ramdisk/fdt and does not care where each one is.

**KERNEL** \
Memory for assembling finalized kernel.

**RAMDISK** \
Memory for assembling finalized ramdisk.

**FDT** \
Memory for assembling finalized FDT.

**PVM_FW** \
Memory for loading finalized protected VM firmware.

**FASTBOOT_DOWNLOAD** \
Memory for use as download buffer in fastboot mode.

### Status Codes Returned

|||
| --- | --- |
| EFI_SUCCESS | Buffer provided successfully |
| EFI_NOT_FOUND | The platform does not have reserved memory, or has no suggested allocation size for this type. |
| EFI_INVALID_PARAMETER | `This` is invalid or any of `OutAddr` and `OutSize` is NULL. |
