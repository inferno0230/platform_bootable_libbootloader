# EFI Android Verified Boot Protocol

This document describes the Android Verified Boot (AVB) protocol. The protocol
defines interfaces that can be used by EFI applications to implement Android
Verified Boot and Fastboot over USB.

|||
| ----------- | ----------- |
| **Status** | Work in progress |
| **Created** | 2024-3-21 |


## EFI_AVB_PROTOCOL

### Summary

This protocol provides interfaces for AVB platform specific operations. These
include reading/writing antirollback indices and persistant values, and
performing AVB public key validation etc. It also defines interfaces that
abstract operations of platform USB controller for handling Fastboot traffic, 
including starting/stopping a Fastboot USB interface and sending/receiving USB
packets.

### GUID

```c
// {6281a893-ac23-4ca7-b281-340ef8168955}
#define EFI_AVB_PROTOCOL_GUID                        \
  {                                                  \
    0x6281a893, 0xac23, 0x4ca7, {                    \
      0xb2, 0x81, 0x34, 0x0e, 0xf8, 0x16, 0x89, 0x55 \
    }                                                \
  }
```

### Revision Number

```c
#define EFI_AVB_PROTOCOL_REVISION 0x00000001
```

### Protocol Interface Structure

```c
typedef struct _EFI_AVB_PROTOCOL {
UINT64 Revision;
EFI_AVB_START_FASTBOOT_USB_INTERFACE  StartFastbootUsbInterface;
EFI_AVB_STOP_FASTBOOT_USB_INTERFACE   StopFastbootUsbInterface;
EFI_AVB_FASTBOOT_USB_RECEIVE          FastbootFastbootUsbReceive;
EFI_AVB_FASTBOOT_USB_SEND             FastbootFastbootUsbSend;
} EFI_AVB_PROTOCOL;
```

#### Parameters

*Revision*  
The revision to which the EFI_AVB_PROTOCOL adheres. All future revisions must be
backwards compatible. If a future version is not backwards compatible, a
different GUID must be used.

*StartFastbootUsbInterface*  
Starts a USB interface for Fastboot traffic. See
[`EFI_AVB_PROTOCOL.StartFastbootUsbInterface()`](#efi_avb_protocolstartfastbootusbinterface).

*StopFastbootUsbInterface*  
Stops the USB interface started by `StopFastbootUsbInterface()`. See
[`EFI_AVB_PROTOCOL.StopFastbootUsbInterface()`](#efi_avb_protocolstopfastbootusbinterface).

*FastbootUsbReceive*  
Polls and receives the next USB packet if avaialble. See
[`EFI_AVB_PROTOCOL.FastbootUsbReceive()`](#efi_avb_protocolfastbootusbreceive).

*FastbootUsbSend*  
Sends a USB packet. See
[`EFI_AVB_PROTOCOL.FastbootUsbSend()`](#efi_avb_protocolfastbootusbsend).


## EFI_AVB_PROTOCOL.StartFastbootUsbInterface()

### Summary

Starts a USB interface for Fastboot.

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI *EFI_AVB_START_FASTBOOT_USB_INTERFACE)(
IN EFI_AVB_PROTOCOL *This
);
```

#### Parameters

*This*  
A pointer to the [`EFI_AVB_PROTOCOL`](#efi_avb_protocol) instance.

#### Description

`StartFastbootUsbInterface()` shoud start and expose a device mode USB inteface
that can be used by `FastbootUsbReceive()` and `FastbootUsbSend()` to exchange
USB packets. In order for the interface to be compatible with the Android
Fastboot tool, the interface setup should meet the following requirement:

* The USB interface should contains two bulk endpoints (in, out).
* Max packet size must be 64 bytes for full-speed, 512 bytes for high-speed and
1024 bytes for Super Speed USB.
* In the USB interface descriptor, `bInterfaceClass` should be "vendor
specific"(0xff), `bInterfaceSubClass` should be 0x42 and `bInterfaceProtocol` 
should be 0x03.
* The USB device dscriptor should set `iSerialNumber` and provide a valid seial
number string.

**Note**: This protocol is not applicable to platforms that only operate in USB
host mode. However, platforms that support xHCI debug capability (DbC) can
present as a USB device and thus communicate with a host. Future revision of
this protocol and Android Fastboot tool may support this usecase.

#### Status Codes Returned

|||
| ----------- | ----------- |
| EFI_SUCCESS | USB interface is started successfully. |
| EFI_INVALID_PARAMETER | A parameter is invalid. |
| EFI_ALREADY_STARTED | USB interface is already started. |
| EFI_DEVICE_ERROR | The physical device reported an error. |

## EFI_AVB_PROTOCOL.StopFastbootUsbInterface()

### Summary

Stops the USB interface started by `StartFastbootUsbInterface()`.

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI *EFI_AVB_STOP_FASTBOOT_USB_INTERFACE)(
IN EFI_AVB_PROTOCOL *This
);
```

#### Parameters

*This*  
A pointer to the [`EFI_AVB_PROTOCOL`](#efi_avb_protocol) instance.

#### Description

`StopFastbootUsbInterface()` should abort any pending transfer and remove the
USB interface started by `StartFastbootUsbInterface()` from the USB descriptors.
Upon successful return, the device should no longer be visible as a Fastboot
device from the host.

#### Status Codes Returned

|||
| ----------- | ----------- |
| EFI_SUCCESS | USB interface is stopped successfully.|
| EFI_INVALID_PARAMETER | A parameter is invalid.|
| EFI_NOT_STARTED | The USB interface is not started.|
| EFI_DEVICE_ERROR | The physical device reported an error.|

## EFI_AVB_PROTOCOL.FastbootUsbReceive()

### Summary

Receives a USB packet from the interface started by
`StartFastbootUsbInterface()`.

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI *EFI_AVB_FASTBOOT_USB_RECEIVE)(
IN EFI_AVB_PROTOCOL *This,
IN OUT UINTN        *BufferSize,
OUT VOID            *Buffer,
);
```

#### Parameters

*This*  
A pointer to the [`EFI_AVB_PROTOCOL`](#efi_avb_protocol) instance.

*BufferSize*  
On entry, the size in bytes of `Buffer`. On exit, the size in bytes of the
packet that was received,

*Buffer*  
A pointer to the data buffer to receive the USB packet.

#### Description

`FastbootUsbReceive()` should poll and, if available, receive the next USB
packet from the Fastboot USB interface into the provided buffer.

#### Status Codes Returned

|||
| ----------- | ----------- |
| EFI_SUCCESS | A new USB packet is received successfully. |
| EFI_INVALID_PARAMETER | A parameter is invalid.|
| EFI_NOT_STARTED | The USB interface is not started.|
| EFI_NOT_READY | No packet has been received from the interface.|
| EFI_BUFFER_TOO_SMALL | Buffer is too small for the next packet. `BufferSize` should be updated to the required size in this case. |
| EFI_DEVICE_ERROR | The physical device reported an error.|

## EFI_AVB_PROTOCOL.FastbootUsbSend()

### Summary

Sends a USB packet from the USB interface started by
`StartFastbootUsbInterface()`.

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI *EFI_AVB_FASTBOOT_USB_SEND)(
IN EFI_AVB_PROTOCOL *This,
IN OUT UINTN        *BufferSize,
IN VOID             *Buffer,
);
```

#### Parameters

*This*  
A pointer to the [`EFI_AVB_PROTOCOL`](#efi_avb_protocol) instance.

*BufferSize*  
On entry, the size in bytes of `Buffer` to be sent. On exit, the size in bytes
of the packet actually sent.

*Buffer*  
A pointer to the data buffer to be sent.

#### Description

`FastbootUsbSend()` should block until either the packet is sent out
successfully or an error occurs.

#### Status Codes Returned

|||
| ----------- | ----------- |
| EFI_SUCCESS | The USB packet is sent successfully. |
| EFI_INVALID_PARAMETER | A parameter is invalid.|
| EFI_NOT_STARTED | The USB interface is not started.|
| EFI_BAD_BUFFER_SIZE | `BufferSize` is greater than the maximum packet size of the USB interface. `BufferSize` should be updated to the maximum packet size in this case. |
| EFI_DEVICE_ERROR | The physical device reported an error.|
