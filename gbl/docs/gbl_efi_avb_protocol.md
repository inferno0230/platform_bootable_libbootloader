# GBL AVB EFI Protocol

This protocol is used to delegate AVB-specific logic to firmware, such as
verifying public keys, setting device states, establishing the root of trust,
managing rollback indexes, and other related tasks.

## GBL_EFI_AVB_PROTOCOL

### GUID
```c                        
// {6bc66b9a-d5c9-4c02-9da9-50af198d912c}
#define GBL_EFI_FASTBOOT_PROTOCOL_GUID               \
  {                                                  \
    0x6bc66b9a, 0xd5c9, 0x4c02, {                    \
      0x9d, 0xa9, 0x50, 0xaf, 0x19, 0x8d, 0x91, 0x2c \
    }                                                \
  }
```

### Revision Number

Note: revision 0 means the protocol is not yet stable and may change in
backwards-incompatible ways.

```c
#define GBL_EFI_AVB_PROTOCOL_REVISION 0x00000000
```

### Protocol Interface Structure

```c
typedef struct _GBL_EFI_AVB_PROTOCOL {
  UINT64 Revision;
  GBL_EFI_AVB_INITIALIZE Initialize;
  GBL_EFI_AVB_READ_IS_CUSTOM_KEY_USED ReadIsCustomKeyUsed;
  GBL_EFI_AVB_SET_DEVICE_STATE SetDeviceState;
  GBL_EFI_AVB_UNINITIALIZE Uninitialize;
} GBL_EFI_AVB_PROTOCOL;
```

### Parameters

#### Revision
The revision to which the `GBL_EFI_AVB_PROTOCOL` adheres. All
future revisions must be backwards compatible. If a future version is not
backwards compatible, a different GUID must be used.

#### Initialize
Initialize FW environment before AVB is getting executed.
[`Initialize()`](#Initialize).

#### ReadIsCustomKeyUsed
Check is custom AVB key is used duing verification.
TODO(b/337846185): mention relation with `verify_public_key` call once added.
[`ReadIsCustomKeyUsed()`](#ReadIsCustomKeyUsed).

#### SetDeviceState
Use provided device state to set-up version binding and ROT on FW side.
[`SetDeviceState()`](#SetDeviceState).

#### Uninitialize
Cleanup FW environment once AVB is executed.
[`Uninitialize()`](#Uninitialize).

TODO(b/337846185): Cover more AVB functionality such as verify keys, rollback
indexes, open dice, etc.
TODO(b/337846185): Detailed (per-method) doc once protocol is finalized.
