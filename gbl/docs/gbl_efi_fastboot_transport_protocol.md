# GBL EFI Fastboot Transport Protocol

This document describes the GBL Fastboot Transport protocol. The protocol
defines interfaces that can be used by EFI applications to implement Fastboot
transport channels.

|||
| ----------- | ----------- |
| **Status** | Work in progress |
| **Created** | 2024-3-21 |


## GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL

### Summary

This protocol defines interfaces that abstract platform Fastboot transport
implementation such as USB/TCP or other custom cahnnels.

### GUID

```c
// {6281a893-ac23-4ca7-b281-340ef8168955}
#define GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL_GUID           \
  {                                                  \
    0x6281a893, 0xac23, 0x4ca7, {                    \
      0xb2, 0x81, 0x34, 0x0e, 0xf8, 0x16, 0x89, 0x55 \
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
| EFI_SUCCESS | Transport is started successfully. |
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
  );
```

### Parameters

#### *This*
A pointer to the [`GBL_EFI_FASTBOOT_TRANSPORT_PROTOCOL`](#gbl_efi_protocol)
instance.

#### *BufferSize*
On entry, the size in bytes of `Buffer`. On exit, the size in bytes of the
data that was received.

#### *Buffer*
A pointer to the data buffer to receive data.

### Description

`Receive()` should poll and, if available, receive available data into the
provided buffer.

On entry, the value of `*BufferSize` should be interpreted as the amount of
data requested by the caller. However, actual received data can be smaller.
Therefore implementation must not block or wait until the buffer is fully
filled, but should instead return on any amount of data received. However the
value minus the received data size can be used as a hint for the next receive
request, which is useful for protocols such as USB/UDP that requires sending a
receive request to the remote endpoint explicitly to receive new data.

The buffer MUST NOT be retained by the callee between invocations.

Example usage:
```c
UNIT8 buf[PKT_SIZE];
UINTN buf_sz = sizeof(buf);
EFI_STATUS res;
do {
    res = proto->Receive(proto, &buf_sz, (void*)buf);
} while(res == EFI_NOT_READY);
```

### Status Codes Returned

|||
| ----------- | ----------- |
| EFI_SUCCESS | Read is successful |
| EFI_INVALID_PARAMETER | A parameter is invalid.|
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

The function is non-blocking and should return immediately. If implementation
does not have available resource i.e. queue is full, to serve the request,
`EFI_NOT_READY` should be returned.

Example usage:
```c
UINT8 buf[PKT_SIZE];
UINTN buf_sz = fill_buf(&buf);
EFI_STATUS res = proto->Send(proto, &buf_sz, (void*)buf);
```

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
remote endpoint or is sent out to the transport. However, to avoid hanging due
to unresponsive host/device, implementation may use timeout internally and
returns `EFI_TIMEOUT` if this happens.

### Status Codes Returned

|||
| ----------- | ----------- |
| EFI_SUCCESS | Transport is stopped successfully.|
| EFI_NOT_STARTED | The transport is not started.|
| EFI_TIMEOUT | Timeout waiting for send to complete|
| EFI_DEVICE_ERROR | The physical device reported an error.|
