# GBL EFI Fastboot Transport Protocol

This document describes the GBL Fastboot Transport protocol. The protocol
defines interfaces that can be used by EFI applications to implement Fastboot
device side logic.

|||
| ----------- | ----------- |
| **Status** | Work in progress |
| **Created** | 2024-3-21 |


## GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL

### Summary

This protocol defines interfaces that abstract platform Fastboot transport
implementation such as USB/TCP or other custom channels.

### GUID

```c
// {edade92c-5c48-440d-849c-e2a0c7e55143}
#define GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL_GUID           \
  {                                                  \
    0xedade92c, 0x5c48, 0x440d, {                    \
      0x84, 0x9c, 0xe2, 0xa0, 0xc7, 0xe5, 0x51, 0x43 \
    }                                                \
  }
```

### Revision Number

```c
#define GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL_REVISION 0x00000000
```

### Protocol Interface Structure

```c
typedef struct _GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL {
  UINT64                                       Revision;
  GBL_EFI_FASTBOOT_TRANSPORT_INTERFACE_START   Start;
  GBL_EFI_FASTBOOT_TRANSPORT_INTERFACE_STOP    Stop;
  GBL_EFI_FASTBOOT_TRANSPORT_RECEIVE           Receive;
  GBL_EFI_FASTBOOT_TRANSPORT_SEND              Send;
  GBL_EFI_FASTBOOT_TRANSPORT_FLUSH             Flush;
  GBL_EFI_FASTBOOT_TRANSPORT_DESCRIPTION       Description;
} GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL;
```

### Parameters

#### **Revision**

The revision to which the GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL adheres. All future
revisions must be backwards compatible. If a future version is not backwards
compatible, a different GUID must be used.

#### **Start**
Starts the transport for Fastboot traffic. See
[`GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL.Start()`](#gbl_efi_fastboot_transport_protocolstart).

#### **Stop**
Stops the transport. See
[`GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL.Stop()`](#gbl_efi_fastboot_transport_protocolstop).

#### **Receive**
Receives data from the transport if available. See
[`GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL.Receive()`](#gbl_efi_fastboot_transport_protocolreceive).

#### **Send**
Sends data to the transport. See
[`GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL.Send()`](#gbl_efi_fastboot_transport_protocolsend).

#### **Flush**
Flushes and waits for all pending sends to complete. See
[`GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL.Flush()`](#gbl_efi_fastboot_transport_protocolflush).

#### **Description**
Returns a string that describe the transport. See
[`GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL.Description()`](#gbl_efi_fastboot_transport_protocoldescription).


## GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL.Start()

### Summary

Start the transport channel.

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI * GBL_EFI_FASTBOOT_TRANSPORT_INTERFACE_START)(
  IN GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL  *This,
  );
```

### Parameters

#### *This*
A pointer to the [`GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL`](#gbl_efi_protocol)
instance.

### Description

The function is responsible for allocating necessary resources and setting up
the transport channel.

### Status Codes Returned

|||
| ----------- | ----------- |
| EFI_SUCCESS | Transport is started successf3ully. |
| EFI_ALREADY_STARTED | The transport is already started. |
| EFI_DEVICE_ERROR | The physical device reported an error. |

## GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL.Stop()

### Summary

Stops the transport interface.

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI * GBL_EFI_FASTBOOT_TRANSPORT_INTERFACE_STOP)(
  IN GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL  *This
  );
```

### Parameters

#### *This*
A pointer to the [`GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL`](#gbl_efi_protocol)
instance.

### Description

The function should abort pending transfers, deallocate resources and stop the
transport channel.

### Status Codes Returned

|||
| ----------- | ----------- |
| EFI_SUCCESS | Transport is stopped successfully.|
| EFI_NOT_STARTED | The transport is not started.|
| EFI_DEVICE_ERROR | The physical device reported an error.|

## GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL.Receive()

### Summary

Receives data from the transport channel

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI * GBL_EFI_FASTBOOT_TRANSPORT_RECEIVE)(
  IN GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL  *This,
  IN OUT UINTN                            *BufferSize,
  OUT VOID                                *Buffer,
  IN GBL_EFI_FASTBOOT_PHASE               Phase,
  );
```

### Parameters

#### *This*
A pointer to the [`GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL`](#gbl_efi_protocol)
instance.

#### *BufferSize*
On entry, the value may represent size of `Buffer` or remaining data size for
the DATA phase. See description below for more details. On exit, it is set to
the size in bytes of the data that was received.

#### *Buffer*
A pointer to the data buffer to receive data.

#### *Phase*
Indicates the fastboot phase when this function is called.

### Description

`Receive()` should poll and, if available, receive available data into the
provided buffer.

If the function is called during fastboot command phase, caller should set
`Phase` to `COMMAND` and `BufferSize` to the size of `Buffer`. Implementation
should return on any fastboot packet received. If provided buffer is not enough
to read the received data, implementation should return `EFI_BUFFER_TOO_SMALL`
and `BufferSize` should be set to the required buffer size.

If the function is called during fastboot data phase, caller should set `Phase`
to `DATA` and `BufferSize` to the smaller between the size of `Buffer` and the
remaining data to be received for the data phase. Partial recieved is allowed.
Implementaion does not need to block until buffer is fully filled. If provided
buffer is not enough to read the received data, implementation should return
`EFI_BUFFER_TOO_SMALL` and `BufferSize` should be set to the required buffer
size. Caller should be prepared to call this API again with updated size for
remaining data.

`Buffer` is caller allocated and managed. Implementation should store the
received data in internal buffer first and then copy to `Buffer`. To improve
performance for `DATA` phase, it is recommended that before copying data to
user, implementation first initiates the next receive asynchronously based on
remaining data size (i.e. input `BufferSize` minus newly received size), so
that the two operations can be done in parallel.

Note: For USB implementation, some host implemetation (i.e. upstream Android)
does not send zero-length-packet to indicate transaction completion, which may
cause host driver to hang. To avoid this, it is recommended that when `Phase` is
`COMMAND`, implementation should only queue single packet request, and when
`Phase` is `DATA`, the USB request size should be no more than the remaining
data size.

### Related Definitions

```c
enum GBL_EFI_FASTBOOT_PHASE {
  COMMAND,
  DATA,
}
```

###

### Status Codes Returned

|||
| ----------- | ----------- |
| EFI_SUCCESS | Read is successful |
| EFI_INVALID_PARAMETER | A parameter is invalid.|
| EFI_BUFFER_TOO_SMALL | The provided buffer is too small for available data.|
| EFI_NOT_STARTED | The transport is not started.|
| EFI_NOT_READY | No data available from the transport.|
| EFI_DEVICE_ERROR | The physical device reported an error.|

## GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL.Send()

### Summary

Sends data to the transport channel.

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI * GBL_EFI_FASTBOOT_TRANSPORT_SEND)(
  IN GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL  *This,
  IN OUT UINTN                            *BufferSize,
  IN CONST VOID                           *Buffer,
  );
```

### Parameters

#### *This*
A pointer to the [`GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL`](#gbl_efi_protocol)
instance.

#### *BufferSize*
On entry, the size in bytes of `Buffer` to be sent. On exit, the size in bytes
of the data that was actually queued or sent.

#### *Buffer*
A pointer to the data buffer to be sent.

### Description

`Buffer` is caller allocated and managed. Implementation should make an
internal copy of the portion of data actually queued.

The function does not need to be blocking and can return immediately once the
data is queued for transfer. If implementation does not have available resource
to serve the request, i.e. queue is full, `EFI_NOT_READY` should be returned.

### Status Codes Returned

|||
| ----------- | ----------- |
| EFI_SUCCESS | Some data is sent successfully. |
| EFI_INVALID_PARAMETER | A parameter is invalid.|
| EFI_NOT_STARTED | The transport is not started.|
| EFI_NOT_READY | The driver is not ready to queue or send new data. |
| EFI_DEVICE_ERROR | The physical device reported an error.|


## GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL.Flush()

### Summary

Waits until all pending TX transfers are completed.

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI * GBL_EFI_FASTBOOT_TRANSPORT_INTERFACE_FLUSH)(
  IN GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL  *This
  );
```

### Parameters

#### *This*
A pointer to the [`GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL`](#gbl_efi_protocol)
instance.

### Description

The function should wait until all data sent via `Send()` either arrives at the
remote endpoint or is sent out to the transport. To avoid hanging due to
unresponsive host/device, implementation may use timeout internally, in which
case `EFI_TIMEOUT` should be returned if this happens.

### Status Codes Returned

|||
| ----------- | ----------- |
| EFI_SUCCESS | Transport is stopped successfully.|
| EFI_NOT_STARTED | The transport is not started.|
| EFI_TIMEOUT | Timeout waiting for send to complete.|
| EFI_DEVICE_ERROR | The physical device reported an error.|


## GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL.Description()

### Summary

Returns a string description of the transport

### Prototype

```c
typedef
EFI_STATUS
(CONST CHAR8 * GBL_EFI_FASTBOOT_TRANSPORT_INTERFACE_DESCRIPTION)(
  IN GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL  *This
  );
```

### Parameters

#### *This*
A pointer to the [`GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL`](#gbl_efi_protocol)
instance.

### Description

Returns a static null-terminated ASCII string that describes the transport.
