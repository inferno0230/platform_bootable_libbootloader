# Buffer Usage in GBL

This doc discusses how GBL (EFI bootloader) gets and uses buffers for various
functionalities.

## OS Load Buffer

GBL needs a sufficiently large and contiguous buffer for loading, fixing up and
assembling various OS images such as boot, init_boot, vendor_boot, dtb, dtbo,
misc etc. This buffer can either be from EFI memory allocation or memory space
reserved by the platform. At run time, GBL tries the following, one after
another, for requesting an OS load buffer.

1. Via
[GBL_EFI_IMAGE_LOADING_PROTOCOL.GetBuffer()](./GBL_EFI_IMAGE_LOADING_PROTOCOL.md#gbl_efi_image_loading_protocolgetbuffer)

   If [GBL_EFI_IMAGE_LOADING_PROTOCOL](./GBL_EFI_IMAGE_LOADING_PROTOCOL.md) is
   implemented, GBL will make a call to
   `GBL_EFI_IMAGE_LOADING_PROTOCOL.GetBuffer()` with input image type set to
   `"gbl_os_load_buffer"` and input size set to 0 (size determined by vendor).
   Vendor returns the size and address of the reserved memory if available. If
   the protocol is not implemented or the API returns NULL, GBL tries 2.

2. Via EFI Memory Allocation

   If 1 does not succeed, GBL allocates OS load buffer via EFI memory
   allocation. The default size is 256mb but can be changed at run time by
   setting EFI variable `"gbl_os_load_buffer_size"` under GBL vendor variable
   GUID `GBL_EFI_VENDOR_GUID`. The variable needs to be a hex string, i.e.
   0xf0000, f0000.

   ```c
   // {5a6d92f3-a2d0-4083-91a1-a50f6c3d9830}
   #define GBL_EFI_VENDOR_GUID                          \
     {                                                  \
       0x5a6d92f3, 0xa2d0, 0x4083, {                    \
         0x91, 0xa1, 0xa5, 0x0f, 0x6c, 0x3d, 0x98, 0x30 \
       }                                                \
     }
   ```

## Fastboot Download Buffer

When booting to fastboot mode, GBL requires a buffer for download. The buffer
is requested following the same process as the case of
[OS Load Buffer](#os-load-buffer):

1. Via
[GBL_EFI_IMAGE_LOADING_PROTOCOL.GetBuffer()](./GBL_EFI_IMAGE_LOADING_PROTOCOL.md#gbl_efi_image_loading_protocolgetbuffer)

   If [GBL_EFI_IMAGE_LOADING_PROTOCOL](./GBL_EFI_IMAGE_LOADING_PROTOCOL.md) is
   implemented, GBL will make a call to
   `GBL_EFI_IMAGE_LOADING_PROTOCOL.GetBuffer()` with input image type set to
   `"gbl_fastboot_buffer"` and input size set to 0 (size determined by
   vendor). Vendor returns the size and address of the reserved memory if
   available. If the protocol is not implemented or the API returns NULL, GBL
   tries 2.

2. Via EFI Memory Allocation

   If 1 does not succeed, GBL allocates fastboot buffer via EFI memory
   allocation. The default size is 256mb but can be changed by setting EFI
   variable `"gbl_fastboot_buffer_size"` under GBL vendor variable GUID
   `GBL_EFI_VENDOR_GUID`. The variable needs to be a hex string, i.e. 0xf0000,
   f0000.

## AARCH64 Kernel Decopmression

GBL can detect and handle compressed kernel for aarch64. However, current
implementation requires allocating a separate piece of memory for storing
decompressed kernel temporarily. This buffer is allocated via EFI memory
allocation.

## AVB

The AVB (Android Verified Boot) implementation in GBL requires allocating
additional memory for constructing commandline argument strings and loading
vbmeta images from disk and any other vendor required partitions for
verification. The memory is allocated via EFI memory allocation.
