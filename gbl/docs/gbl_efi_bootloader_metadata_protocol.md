# GBL EFI Bootloader Metadata Protocol

The protocol defines interfaces that can be used by EFI applications
to query and manipulate boot slots.

See this [document](./gbl_ab_boot_flow.md) for details on how GBL uses this
protocol to implement A/B flows.

| **Status**  | Work in progress |
|:------------|-----------------:|
| **Created** |        2024-9-17 |

## GBL_EFI_BOOTLOADER_METADATA_PROTOCOL

### Summary

This protocol provides interfaces for platform specific boot slot operations,
such as determining the number of slots and the current target slot, and
changing the target boot slot.

### Glossary

In the context of this protocol, persistent storage refers to storage that is
preserved across warm reboots, but may not survive a cold reboot of the device.

### GUID

```c
// {d382db1b-9ac2-11f0-84c7-047bcba96019}
#define GBL_EFI_BOOTLOADER_METADATA_PROTOCOL_GUID                \
  {                                                  \
    0xd382db1b, 0x9ac2, 0x11f0, {                    \
      0x84, 0xc7, 0x04, 0x7b, 0xcb, 0xa9, 0x60, 0x19 \
    }                                                \
  }
```

### Protocol Revision

```c
#define GBL_EFI_BOOTLOADER_METADATA_PROTOCOL_REVISION GBL_PROTOCOL_REVISION(0, 2)
```

See [GBL Custom Protocol Revisions](efi_protocols.md#gbl-custom-protocol-revisions) for details about protocol revisions.

### Protocol Interface Structure

```c
typedef struct GBL_EFI_BOOTLOADER_METADATA_PROTOCOL {
  UINT64                                                Revision;
  GBL_EFI_BOOTLOADER_METADATA_LOAD_BOOT_DATA            LoadBootData;
  GBL_EFI_BOOTLOADER_METADATA_GET_SLOT_INFO             GetSlotInfo;
  GBL_EFI_BOOTLOADER_METADATA_GET_CURRENT_SLOT          GetCurrentSlot;
  GBL_EFI_BOOTLOADER_METADATA_SET_ACTIVE_SLOT           SetActiveSlot;
  GBL_EFI_BOOTLOADER_METADATA_GET_BOOT_MODE_OVERRIDE    GetBootModeOverride;
} GBL_EFI_BOOTLOADER_METADATA_PROTOCOL;
```

### Parameters

**Revision**

The revision to which the `GBL_EFI_BOOTLOADER_METADATA_PROTOCOL` adheres.
All future version must be backwards compatible.
If a future version is not backwards compatible, a different GUID must be used.

**LoadBootData**

Loads slot metadata from persistent storage. Other slot operations may call
this method internally.
See [`GBL_EFI_BOOTLOADER_METADATA_PROTOCOL.LoadBootData()`](#gbl_efi_bootloader_metadata_protocol_loadbootdata).

**GetSlotInfo**

Returns information about a slot by index.
See [`GBL_EFI_BOOTLOADER_METADATA_PROTOCOL.GetSlotInfo()`](#gbl_efi_bootloader_metadata_protocol_getslotinfo).

**GetCurrentSlot**

Returns the information of the currently booted slot.
See [`GBL_EFI_BOOTLOADER_METADATA_PROTOCOL.GetCurrentSlot()`](#gbl_efi_bootloader_metadata_protocol_getcurrentslot).

**SetActiveSlot**

Marks the specified slot as the active boot target.
See [`GBL_EFI_BOOTLOADER_METADATA_PROTOCOL.SetActiveSlot()`](#gbl_efi_bootloader_metadata_protocol_setactiveslot).

**GetBootModeOverride**

Returns the boot mode override.
See [`GBL_EFI_BOOTLOADER_METADATA_PROTOCOL.GetBootModeOverride()`](#gbl_efi_bootloader_metadata_protocol_getbootmodeoverride).

## GBL_EFI_BOOTLOADER_METADATA_PROTOCOL.LoadBootData()

### Summary

Loads metadata about system boot slots.

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI * GBL_EFI_BOOTLOADER_METADATA_LOAD_BOOT_DATA)(
    IN GBL_EFI_BOOTLOADER_METADATA_PROTOCOL*  Self,
    OUT GBL_EFI_SLOT_METADATA_BLOCK*          Metadata,
);
```

### Related Definitions

```c
typedef enum _GBL_EFI_SLOT_MERGE_STATUS {
  GBL_EFI_SLOT_MERGE_STATUS_NONE = 0,
  GBL_EFI_SLOT_MERGE_STATUS_UNKNOWN,
  GBL_EFI_SLOT_MERGE_STATUS_SNAPSHOTTED,
  GBL_EFI_SLOT_MERGE_STATUS_MERGING,
  GBL_EFI_SLOT_MERGE_STATUS_CANCELLED,
} GBL_EFI_SLOT_MERGE_STATUS;

typedef struct _GBL_EFI_SLOT_METADATA_BLOCK {
  // Value of 1 if persistent metadata tracks slot unbootable reasons.
  UINT8 UnbootableMetadata;
  UINT8 MaxRetries;
  UINT8 SlotCount;
  // See the definition of GBL_EFI_SLOT_MERGE_STATUS.
  UINT8  MergeStatus;
} GBL_EFI_SLOT_METADATA_BLOCK;
```

### Parameters

*Self*

A pointer to the [`GBL_EFI_BOOTLOADER_METADATA_PROTOCOL`](#protcol-interface-structure)
instance.

*Metadata*

On return contains device-specific immutable information about the AB slot
implementation. See [`Related Definitions`](#related-definitions) for the layout
of the metadata structure and its fields.

### Description

In addition to information about individual slots, EFI applications need
overarching metadata about AB boot slot implementations.
In particular, implementations might not store persistent metadata detailing why
specific slots are not bootable (i.e. unbootable metadata). Developers may want
to know whether a device supports unbootable metadata to ease in debugging.

Certain operations may be prohibited due to the device's A/B merge status.
For more information about the *MergeStatus* field and Android Virtual A/B, see
the documentation
[here](https://source.android.com/docs/core/ota/virtual_ab/implement).

### Status Codes Returned

| Return Code             | Semantics                                                                                                     |
|:------------------------|:--------------------------------------------------------------------------------------------------------------|
| `EFI_SUCCESS`           | Slot metadata was successfully read from persistent storage.                                                  |
| `EFI_INVALID_PARAMETER` | One of *Self* or *Metadata* is `NULL` or improperly aligned.                                                  |
| `EFI_DEVICE_ERROR`      | There was an error while performing the read operation.                                                       |

## GBL_EFI_BOOTLOADER_METADATA_PROTOCOL.GetSlotInfo()

### Summary

Queries info about a boot slot by index.

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI * GBL_EFI_BOOTLOADER_METADATA_GET_SLOT_INFO)(
    IN GBL_EFI_BOOTLOADER_METADATA_PROTOCOL*  Self,
    IN UINT8                                  Idx,
    OUT GBL_EFI_SLOT_INFO*                    Info,
)
```

### Related Definitions

```c
typedef enum _GBL_EFI_SLOT_UNBOOTABLE_REASON {
  UNKNOWN_REASON = 0,
  NO_MORE_TRIES,
  SYSTEM_UPDATE,
  USER_REQUESTED,
  VERIFICATION_FAILURE,
} GBL_EFI_SLOT_UNBOOTABLE_REASON;

typedef struct _GBL_EFI_SLOT_INFO {
    // One UTF-8 encoded single character
    UINT32 Suffix;
    // Any value other than those explicitly enumerated in
    // GBL_EFI_SLOT_UNBOOTABLE_REASON
    // will be interpreted as UNKNOWN_REASON.
    UINT8 UnbootableReason;
    UINT8  Priority;
    UINT8  Tries;
    // Value of 1 if slot has successfully booted
    UINT8  Successful;
} GBL_EFI_SLOT_INFO;
```

### Parameters

*Self*

A pointer to the [`GBL_EFI_BOOTLOADER_METADATA_PROTOCOL`](#protcol-interface-structure)
instance.

*Idx*

The index of the slot to query.

*Info*

On exit contains the metadata for the specified slot.
See [Related Definitions](#related-definitions-1)
for the layout and fields of the metadata structure.

### Description

Developers and EFI applications may wish to query metadata of arbitrary boot
slots as part of debugging or logging.

### Status Codes Returned

| Return Code             | Semantics                                                                                                     |
|:------------------------|:--------------------------------------------------------------------------------------------------------------|
| `EFI_SUCCESS`           | The call completed successfully.                                                                              |
| `EFI_INVALID_PARAMETER` | One of *Self* or *Info* is `NULL` or improperly aligned, or the value of *Idx* invalid.                       |
| `EFI_DEVICE_ERROR`      | There was an error reading metadata from persistent storage.                                                  |

## GBL_EFI_BOOTLOADER_METADATA_PROTOCOL.GetCurrentSlot()

### Summary

Returns the information of the currently booted slot.

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI * GBL_EFI_BOOTLOADER_METADATA_GET_CURRENT_SLOT)(
    IN GBL_EFI_BOOTLOADER_METADATA_PROTOCOL*  Self,
    OUT GBL_EFI_SLOT_INFO*                    Info,
);
```

### Parameters

*Self*

A pointer to the [`GBL_EFI_BOOTLOADER_METADATA_PROTOCOL`](#protcol-interface-structure)
instance.

*Info*

On exit contains the metadata for the current slot.
See the definition for [`GBL_EFI_SLOT_INFO`](#related-definitions-1)
for the structure definition.

### Description

Returns the information of the currently booted slot.

This is identical to knowing the index of the current slot and calling
`GetSlotInfo()` with that index.

### Status Codes Returned

| Return Code             | Semantics                          |
|:------------------------|:---------------------------------- |
| `EFI_SUCCESS`           | The call completed successfully.   |
| `EFI_INVALID_PARAMETER` | One of *Self* or *Info* is `NULL`. |

## GBL_EFI_BOOTLOADER_METADATA_PROTOCOL.SetActiveSlot()

### Summary

Sets the active slot by index. Makes it the highest priority bootable slot.

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI * GBL_EFI_BOOTLOADER_METADATA_SET_ACTIVE_SLOT)(
    IN GBL_EFI_BOOTLOADER_METADATA_PROTOCOL*  Self,
    IN UINT8                                  Idx,
);
```

### Parameters

*Self*

A pointer to the [`GBL_EFI_BOOTLOADER_METADATA_PROTOCOL`](#protcol-interface-structure)
instance.

*Idx*

The index of the new active slot.

### Description

Explicitly sets the target boot slot to the one defined by `Idx`.
This clears any unbootable reason metadata the slot may have, resets its tries
remaining to a device specific default, resets its priority to a device specific
default, sets the priority of all other slots to be lower than that of the
target, and clears the slot's *Successful* flag.
All these changes **MUST** be visible in subsequent calls to `GetSlotInfo()`.
Depending on device policy, e.g. lock state, changing the target boot slot
explicitly may be prohibited.

### Status Codes Returned

| Return Code             | Semantics                                                                                                     |
|:------------------------|:--------------------------------------------------------------------------------------------------------------|
| `EFI_SUCCESS`           | The call completed successfully.                                                                              |
| `EFI_INVALID_PARAMETER` | One of *Self* or *Info* is `NULL` or improperly aligned, or the value of *Idx* was invalid.                   |
| `EFI_DEVICE_ERROR`      | There was an error reading metadata from persistent storage.                                                  |
| `EFI_ACCESS_DENIED`     | Device policy prohibited the boot slot target change.                                                         |

## GBL_EFI_BOOTLOADER_METADATA_PROTOCOL.GetBootModeOverride()

### Summary

Gets the boot mode override.

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI * GBL_EFI_BOOTLOADER_METADATA_GET_BOOT_MODE_OVERRIDE)(
    IN GBL_EFI_BOOTLOADER_METADATA_PROTOCOL*  Self,
    OUT UINT32*                               Mode,
);
```

### Related Definitions

```c
typedef enum _GBL_EFI_BOOT_MODE_OVERRIDE {
  GBL_EFI_BOOT_MODE_OVERRIDE_NONE,
  GBL_EFI_BOOT_MODE_OVERRIDE_BOOTLOADER,
  GBL_EFI_BOOT_MODE_OVERRIDE_RECOVERY,
} GBL_EFI_BOOT_MODE_OVERRIDE;
```

### Parameters

*Self*

A pointer to the [`GBL_EFI_BOOTLOADER_METADATA_PROTOCOL`](#protcol-interface-structure)
instance.

*Mode*

On exit contains the overridding boot mode.
See the definition of `GBL_EFI_BOOT_MODE_OVERRIDE` for the possible value.

### Description

Devices often define custom mechanisms for determining whether to enter
bootloader or recovery mode on boot. For example, press and hold the
"volume down" button while booting the device.

This method returns whether the device boot mode is overridden by a hardware
trigger, and return the overridding boot mode.

**Note:** This method should ONLY return boot mode caused by hardware button
press. It must not check the boot mode provided by metadata stored on persistent
storage such as `misc` partition.

### Status Codes Returned

| Return Code             | Semantics                                                                                                     |
|:------------------------|:--------------------------------------------------------------------------------------------------------------|
| `EFI_SUCCESS`           | The call completed successfully.                                                                              |
| `EFI_INVALID_PARAMETER` | One of *Self* or *Mode* is `NULL` or improperly aligned.                                                      |
