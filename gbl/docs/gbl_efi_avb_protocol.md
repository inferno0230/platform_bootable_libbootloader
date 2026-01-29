# GBL EFI Android Verified Boot Protocol

|             |                  |
| :---------- | :--------------- |
| **Status**  | Work in progress |
| **Created** | 2024-11-15       |

## GBL_EFI_AVB_PROTOCOL

### Summary

Android Verified Boot ([AVB][avb]) is a process of assuring the end user of the
integrity of the software running on a device. This protocol allows
vendor-specific [AVB][avb] logic to be implemented by the firmware, enabling
device-specific security mechanisms to ensure the integrity of the HLOS.

The `GBL_EFI_AVB_PROTOCOL` is not required for the development GBL flavor, which
is intended to support basic Android boot functionality on unlocked development
boards. However, this protocol must be implemented on production devices.

### GUID

```c
// {6bc66b9a-d5c9-4c02-9da9-50af198d912c}
#define GBL_EFI_AVB_PROTOCOL_UUID                    \
  {                                                  \
    0x6bc66b9a, 0xd5c9, 0x4c02, {                    \
      0x9d, 0xa9, 0x50, 0xaf, 0x19, 0x8d, 0x91, 0x2c \
    }                                                \
  }
```

### Revision Number

```c
#define GBL_EFI_AVB_PROTOCOL_REVISION GBL_PROTOCOL_REVISION(0, 5)
```

See
[GBL Custom Protocol Revisions](efi_protocols.md#gbl-custom-protocol-revisions)
for details about protocol revisions.

### Protocol Interface Structure

```c
typedef struct _GBL_EFI_AVB_PROTOCOL {
  UINT64 Revision;
  GBL_EFI_AVB_READ_PARTITIONS_TO_VERIFY ReadPartitionsToVerify;
  GBL_EFI_AVB_READ_DEVICE_STATUS ReadDeviceStatus;
  GBL_EFI_AVB_VALIDATE_VBMETA_PUBLIC_KEY ValidateVbmetaPublicKey;
  GBL_EFI_AVB_READ_ROLLBACK_INDEX ReadRollbackIndex;
  GBL_EFI_AVB_WRITE_ROLLBACK_INDEX WriteRollbackIndex;
  GBL_EFI_AVB_READ_PERSISTENT_VALUE ReadPersistentValue;
  GBL_EFI_AVB_WRITE_PERSISTENT_VALUE WritePersistentValue;
  GBL_EFI_AVB_HANDLE_VERIFICATION_RESULT HandleVerificationResult;
  GBL_EFI_AVB_WRITE_LOCK_STATE WriteLockState;
  GBL_EFI_AVB_FACTORY_DATA_RESET FactoryDataReset;
  GBL_EFI_AVB_READ_FACTORY_DATA_RESET_PARTITIONS ReadFactoryDataResetPartitions;
} GBL_EFI_AVB_PROTOCOL;
```

### Parameters

#### Revision

The revision to which the `GBL_EFI_AVB_PROTOCOL` adheres. All future revisions
must be backwards compatible. If a future version is not backwards compatible, a
different GUID must be used.

#### ReadPartitionsToVerify

Retrieves the list of additional partitions to be verified, beyond the standard
set loaded and verified by GBL. See
[`ReadPartitionsToVerify()`][readpartitionstoverify] for more information.

#### ReadDeviceStatus

Retrieves the current device status, including its lock state and dm-verity
error indication. See [`ReadDeviceStatus()`][readdevicestatus] for more
information.

#### ValidateVbmetaPublicKey

Validates proper public key is used to sign HLOS artifacts. See
[`ValidateVbmetaPublicKey()`][validatevbmetapublickey] for more information.

#### ReadRollbackIndex

Retrieves the rollback index corresponding to the provided index location. See
[`ReadRollbackIndex()`][readrollbackindex] for more information.

#### WriteRollbackIndex

Writes the rollback index corresponding to the provided index location. See
[`WriteRollbackIndex()`][writerollbackindex] for more information.

#### ReadPersistentValue

Retrieves the persistent value for the provided name. See
[`ReadPersistentValue()`][readpersistentvalue] for more information.

#### WritePersistentValue

Writes or clears the persistent value for the provided name. See
[`WritePersistentValue()`][writepersistentvalue] for more information.

#### HandleVerificationResult

Handles the AVB verification result (e.g., updating the Root of Trust, setting
device state, displaying UI warnings/errors, handling anti-tampering, etc.). See
[`HandleVerificationResult()`][handleverificationresult] for more information.

#### WriteLockState

Locks or unlocks the device lock or device critical lock. See
[`WriteLockState()`][writelockstate] for more information.

#### FactoryDataReset

Performs a factory data reset (FDR), securely erasing all user data. See
[`FactoryDataReset()`][factorydatareset] for more information.

#### ReadFactoryDataResetPartitions

Provides the set of non-secure-storage partitions that should be erased during a
factory data reset. See
[`ReadFactoryDataResetPartitions()`][readfactorydataresetpartitions] for more
information.

## Common Definitions

### GBL_EFI_AVB_PARTITION_NAME

```
typedef struct {
  UINTN Length,
  CHAR8 *Name
} GBL_EFI_AVB_PARTITION_NAME;
```

#### Length

On input, the length of the `Name` buffer. On output, the length of the data
copied into `Name` without termination.

#### Name

Points to a buffer of size `Length`. On output, the buffer should be filled with
the partition name as UTF-8. Termination is not required, and no embedded
terminators are allowed within the output `Length`.

## GBL_EFI_AVB_PROTOCOL.ReadPartitionsToVerify()

### Summary

Retrieves the list of additional partitions to be verified, beyond the standard
set loaded and verified by GBL.

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI *GBL_EFI_AVB_READ_PARTITIONS_TO_VERIFY) (
  IN GBL_EFI_AVB_PROTOCOL *Self,
  IN OUT UINTN *NumPartitions,
  IN OUT GBL_EFI_AVB_PARTITION *Partitions);
```

### Related Definitions

#### GBL_EFI_AVB_PARTITION_FLAGS

```c
typedef UINT64 GBL_EFI_AVB_PARTITION_FLAGS;
STATIC CONST GBL_EFI_AVB_PARTITION_FLAGS GBL_EFI_AVB_PARTITION_OPTIONAL = 0x1 << 0;
```

##### GBL_EFI_AVB_PARTITION_OPTIONAL

Flag indicating the partition is optional for loading/verification. This allows
firmware to handle its absence at runtime instead of triggering a GBL failure.
If set, GBL can boot even if the partition is missing or not referenced by the
`vbmeta` header. Otherwise, the partition is required, and its absence causes
GBL boot failure in locked mode.

#### GBL_EFI_AVB_PARTITION

```c
typedef
struct GblEfiAvbPartition {
  GBL_EFI_AVB_PARTITION_NAME BaseName;
  GBL_EFI_AVB_PARTITION_FLAGS Flags;
} GBL_EFI_AVB_PARTITION;
```

##### BaseName

Slotless partition name (e.g. `boot` for `boot_a`). See Common Definitions for
the `GBL_EFI_AVB_PARTITION_NAME` struct definition.

#### Flags

A bitmask of flags providing additional metadata for a partition request. See
[`GBL_EFI_AVB_PARTITION_FLAGS`](#gbl_efi_avb_partition_flags) for details.

### Parameters

#### Self

A pointer to the `GBL_EFI_AVB_PROTOCOL` instance.

#### NumPartitions

Number of `Partitions` available to be filled by the FW. Must be updated to the
number of partitions returned. If there are no extra partitions to be verified,
`NumPartitions` must be set to 0.

#### Partitions

Pointer to an array of [`GBL_EFI_AVB_PARTITION`](#gbl_efi_avb_partition) with
`NumPartitions` elements, to be filled by the FW with additional partitions that
GBL will load and verify.

### Description

GBL loads and verifies a default set of partitions required to boot the HLOS.
For example, in case of Android, GBL loads and verifies the following standard
set of partitions: `boot`, `init_boot`, `vendor_boot`, `vendor_kernel_boot`,
`dtb`, `dtbo`, and `pvmfw`, which are used to boot the system.

This method allows the firmware to specify extra non-standard partitions that
GBL will also load and verify, both to extend the integrity check and to enable
the firmware to handle device-specific partitions content via
[`HandleVerificationResult()`][handleverificationresult] once verification is
complete.

For example, to provide N additional partitions, firmware must update the
`NumPartitions` to N and fill first N elements of `Partitions` following the
[`GBL_EFI_AVB_PARTITION`](#gbl_efi_avb_partition) format. If no extra partitions
are requested to be verified, `NumPartitions` must be set to 0 or
`EFI_UNSUPPORTED` is returned.

If a requested partition (excluding those marked as optional) doesn't exist or
lacks a corresponding hash descriptor in `vbmeta` or a chained partition, it
cannot be verified. GBL will handle this case as follows:

1. For a locked device: `RED` boot status color, so fail to boot.
2. For an unlocked device: `ORANGE` boot status color, still can boot.

### Status Codes Returned

| Return Code            | Semantics                                                                                                                                                          |
| :--------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `EFI_SUCCESS`          | Successfully provided additional partitions to verify                                                                                                              |
| `EFI_UNSUPPORTED`      | No extra partitions need to be verified                                                                                                                            |
| `EFI_BUFFER_TOO_SMALL` | Provided list of `Partitions` is too small; `NumPartitions` has been updated with the required amount. GBL will call this method again with extended `Partitions`. |
| `EFI_BAD_BUFFER_SIZE`  | One of provided `Partition.NameLen` values is not sufficient to hold the partition name. GBL will fail to boot.                                                    |

## GBL_EFI_AVB_PROTOCOL.ReadDeviceStatus()

### Summary

Allows the firmware to provide current device status, including its lock state
and dm-verity error indication in a vendor-specific way.

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI *GBL_EFI_AVB_READ_DEVICE_STATUS) (
  IN GBL_EFI_AVB_PROTOCOL *Self,
  OUT GBL_EFI_AVB_DEVICE_STATUS *StatusFlags);
```

### Related Definitions

#### GBL_EFI_AVB_DEVICE_STATUS

```c
typedef UINT64 GBL_EFI_AVB_DEVICE_STATUS;

STATIC CONST GBL_EFI_AVB_DEVICE_STATUS GBL_EFI_AVB_DEVICE_STATUS_UNLOCKED = 0x1 << 0;
STATIC CONST GBL_EFI_AVB_DEVICE_STATUS GBL_EFI_AVB_DEVICE_STATUS_DM_VERITY_FAILED = 0x1 << 1;
STATIC CONST GBL_EFI_AVB_DEVICE_STATUS GBL_EFI_AVB_DEVICE_STATUS_UNLOCKED_CRITICAL = 0x1 << 2;
STATIC CONST GBL_EFI_AVB_DEVICE_STATUS GBL_EFI_AVB_DEVICE_STATUS_UNLOCKABLE = 0x1 << 3;
```

##### GBL_EFI_AVB_DEVICE_STATUS_UNLOCKED

Flag indicating that the device is unlocked.

##### GBL_EFI_AVB_DEVICE_STATUS_DM_VERITY_FAILED

Flag indicating that the device rebooted due to a dm-verity error.

##### GBL_EFI_AVB_DEVICE_STATUS_UNLOCKED_CRITICAL

Flag indicating that the device is unlocked for critical operations. These
operations include flashing raw storage devices and modifying partition tables.

##### GBL_EFI_AVB_DEVICE_STATUS_UNLOCKABLE

Flag indicating that the device bootloader can be unlocked. Corresponds to the
["OEM unlocking"][oem_unlocking] option in the booted OS.

The `UNLOCKABLE` status applies to both the
[`DEVICE`](#gbl_efi_avb_device_status_unlocked) lock and the
[`CRITICAL`](#gbl_efi_avb_device_status_unlocked_critical) lock.

### Parameters

#### Self

A pointer to the `GBL_EFI_AVB_PROTOCOL` instance.

#### StatusFlags

An output parameter to be updated by firmware with ORed flags detailing the AVB
device status. All bits not explicitly defined must be set to zero. See related
definitions above for the semantics of each flag value.

### Description

This method allows the firmware to provide GBL with the current AVB device
status, covering:

1. `GBL_EFI_AVB_DEVICE_STATUS_UNLOCKED` - Indicates the device is
   [unlocked][unlocked]. GBL treats unlocked devices as being in the `orange`
   boot state, skipping certain verification enforcements and allowing boot to
   proceed with reduced security guarantees. See
   [unlocked_devices][boot_flow_orange].
2. `GBL_EFI_AVB_DEVICE_STATUS_DM_VERITY_FAILED` - Indicates the device rebooted
   due to a dm-verity hashtree corruption [error][dmv_error]. In this case, GBL
   passes `AVB_SLOT_VERIFY_FLAGS_RESTART_CAUSED_BY_HASHTREE_CORRUPTION` to
   `libavb`. Unless the library detects new OS images, this results in a
   `GBL_EFI_AVB_BOOT_COLOR_RED_EIO` flag, requiring user additional confirmation
   before proceeding in degraded mode.
3. `GBL_EFI_AVB_DEVICE_STATUS_UNLOCKED_CRITICAL` - Indicates the device is
   unlocked for critical operations.
4. `GBL_EFI_AVB_DEVICE_STATUS_UNLOCKABLE` - Indicates that the device can be
   unlocked. If the device is not unlockable, calls to
   [`WriteLockState()`][writelockstate] with a _State_ parameter of value
   `GBL_EFI_AVB_LOCK_STATE_UNLOCKED` will fail. See
   [https://source.android.com/docs/core/architecture/bootloader/locking_unlocking].

GBL may call this method multiple times within a single boot session. If the
method returns an error, GBL rejects the boot attempt.

### Status Codes Returned

| Return Code             | Semantics                                              |
| :---------------------- | :----------------------------------------------------- |
| `EFI_SUCCESS`           | A device status is successfully returned.              |
| `EFI_INVALID_PARAMETER` | Unexpected arguments combination. GBL rejects to boot. |

## GBL_EFI_AVB_PROTOCOL.ValidateVbmetaPublicKey()

### Summary

Allows the firmware to verify the public key used to sign the `vbmeta` partition
in a vendor-specific way.

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI *GBL_EFI_AVB_VALIDATE_VBMETA_PUBLIC_KEY) (
  IN GBL_EFI_AVB_PROTOCOL *Self,
  IN UINTN PublicKeyLength,
  IN CONST UINT8 *PublicKeyData,
  IN UINTN PublicKeyMetadataLength,
  IN CONST UINT8 *PublicKeyMetadata,
  /* GBL_EFI_AVB_KEY_VALIDATION_STATUS */ OUT UINT32 *ValidationStatus);
```

### Related Definitions

#### GBL_EFI_AVB_KEY_VALIDATION_STATUS

```c
// Vbmeta key validation status.
//
// https://source.android.com/docs/security/features/verifiedboot/boot-flow#locked-devices-with-custom-root-of-trust
enum {
    GBL_EFI_AVB_KEY_VALIDATION_STATUS_INVALID,
    GBL_EFI_AVB_KEY_VALIDATION_STATUS_VALID_CUSTOM_KEY,
    GBL_EFI_AVB_KEY_VALIDATION_STATUS_VALID,
};

typedef uint32_t GBL_EFI_AVB_KEY_VALIDATION_STATUS;
```

##### GBL_EFI_AVB_KEY_VALIDATION_STATUS_INVALID

The public key is not valid. The device cannot continue the boot process for
locked devices; GBL reports a `RED` status and resets. Unlocked devices can
still boot with an `ORANGE` state.

##### GBL_EFI_AVB_KEY_VALIDATION_STATUS_VALID_CUSTOM_KEY

The public key is valid but not fully trusted. GBL continues booting a locked
device with a `YELLOW` state and an unlocked device with an `ORANGE` state.

##### GBL_EFI_AVB_KEY_VALIDATION_STATUS_VALID

The public key is valid and trusted, so the device can continue the boot process
for both locked and unlocked states.

### Parameters

#### Self

A pointer to the `GBL_EFI_AVB_PROTOCOL` instance.

#### PublicKeyLength

Specifies the length of the public key provided by `PublicKeyData`.

#### PublicKeyData

A pointer to the public key extracted from `vbmeta`. Guaranteed to contain valid
data of length `PublicKeyLength`.

#### PublicKeyMetadataLength

Specifies the length of the public key metadata provided by `PublicKeyMetadata`.
Guaranteed to be 0 in case of `NULL` `PublicKeyMetadata`.

#### PublicKeyMetadata

A pointer to public key metadata provided using the `--public_key_metadata`
`avbtool`'s flag. May be `NULL` if no public key metadata is provided.

#### ValidationStatus

An output parameter that communicates the verification status to GBL. `VALID`
and `VALID_CUSTOM_KEY` are interpreted as successful validation statuses.

### Description

This method allows FW to perform device-specific validation of the public key
extracted from the `vbmeta` partition. This typically involves checking the
provided key against a hardware-trusted root of trust or a pre-provisioned key
stored in secure firmware.

`ValidateVbmetaPublicKey` must set `ValidationStatus` and return `EFI_SUCCESS`.
Any return value other than `EFI_SUCCESS` is treated as a fatal verification
error, resulting in a `RED` state being reported and GBL failing to boot, even
if the device is unlocked.

GBL calls this function once per AVB verification session.

### Status Codes Returned

| Return Code             | Semantics                                              |
| :---------------------- | :----------------------------------------------------- |
| `EFI_SUCCESS`           | Public key validation was successfully completed.      |
| `EFI_INVALID_PARAMETER` | Unexpected arguments combination. GBL rejects to boot. |

## GBL_EFI_AVB_PROTOCOL.ReadRollbackIndex()

### Summary

Allows the firmware to provide rollback index for the provided index location to
GBL in a vendor-specific way.

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI *GBL_EFI_AVB_READ_ROLLBACK_INDEX) (
  IN GBL_EFI_AVB_PROTOCOL *Self,
  IN UINTN IndexLocation,
  OUT UINT64 *RollbackIndex);
```

### Parameters

#### Self

A pointer to the `GBL_EFI_AVB_PROTOCOL` instance.

#### IndexLocation

The location of the rollback index to be provided by this method.

#### RollbackIndex

An output parameter used to return the rollback index corresponding to the
provided `IndexLocation`.

### Description

GBL requests rollback indexes to compare against the value provided in the
vbmeta header. This prevents a locked device from booting if the rollback index
provided by the partition is smaller than the value previously written using
[`WriteRollbackIndex`][protocolwriterollbackindex] during the last successful
boot ensuring [rollback protection][rp] in case of an OTA.

GBL only requests rollback indexes for `IndexLocation` equals `0` as a global
HLOS index or locations specified in the corresponding chained partition
descriptors. Returning any error in such cases causes GBL boot failure for
locked devices.

### Status Codes Returned

| Return Code             | Semantics                                                                                 |
| :---------------------- | :---------------------------------------------------------------------------------------- |
| `EFI_SUCCESS`           | The rollback index value is successfully returned.                                        |
| `EFI_NOT_FOUND`         | The requested rollback index isn't supported, so cannot be returned. GBL rejects to boot. |
| `EFI_INVALID_PARAMETER` | Unexpected arguments combination. GBL rejects to boot.                                    |

## GBL_EFI_AVB_PROTOCOL.WriteRollbackIndex()

### Summary

Allows the firmware to update rollback index for the provided index location in
a vendor-specific way.

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI *GBL_EFI_AVB_WRITE_ROLLBACK_INDEX) (
  IN GBL_EFI_AVB_PROTOCOL *Self,
  IN UINTN IndexLocation,
  IN UINT64 RollbackIndex);
```

### Parameters

#### Self

A pointer to the `GBL_EFI_AVB_PROTOCOL` instance.

#### IndexLocation

The location of the rollback index to be set by this method.

#### RollbackIndex

A rollback index value to be set for the provided `IndexLocation`.

### Description

For a locked device, if a known-good slot is successfully verified, GBL updates
rollback indexes to the value provided in the vbmeta header in accordance with
`libavb` [requirements][update_ri]. This prevents a locked device from booting a
previous version of HLOS on the next boot, ensuring [rollback protection][rp] in
case of an OTA.

GBL only updates rollback indexes for `IndexLocation` equals `0` as a global
HLOS index or locations specified in the corresponding chained partition
descriptors. Returning any error in such cases causes GBL boot failure for
locked devices.

### Status Codes Returned

| Return Code             | Semantics                                                                                |
| :---------------------- | :--------------------------------------------------------------------------------------- |
| `EFI_SUCCESS`           | The rollback index value is successfully updated.                                        |
| `EFI_NOT_FOUND`         | The requested rollback index isn't supported, so cannot be updated. GBL rejects to boot. |
| `EFI_INVALID_PARAMETER` | Unexpected arguments combination. GBL rejects to boot.                                   |

## GBL_EFI_AVB_PROTOCOL.ReadPersistentValue()

### Summary

Allows the firmware to read a persistent value associated with the given name in
a vendor-specific manner.

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI *GBL_EFI_AVB_READ_PERSISTENT_VALUE) (
  IN GBL_EFI_AVB_PROTOCOL *Self,
  IN CONST CHAR8 *Name,
  IN OUT UINTN *ValueSize,
  OUT UINT8 *Value);
```

### Parameters

#### Self

A pointer to the `GBL_EFI_AVB_PROTOCOL` instance.

#### Name

Points to null-terminated UTF-8 name for the requested persistent value.

#### ValueSize

On input, points to the size of the provided `Value` buffer, or `0` if GBL only
wants to check the value's availability. On output, the firmware should update
it to reflect the actual size of the value.

#### Value

Points to the buffer of `ValueSize` bytes to be filled by FW with a requested
value. May be `NULL` if GBL only wants to check value's availability.

### Description

GBL requests `avb.persistent_digest.<partition_name>` persistent values to
support the [persistent digest][pd] `libavb` feature. Additionally, GBL may
request the `avb.managed_verity_mode` persistent value to detect HLOS updates to
handle [dm-verity][dmv_error] errors and EIO mode.

### Status Codes Returned

| Return Code             | Semantics                                                                                                                     |
| :---------------------- | :---------------------------------------------------------------------------------------------------------------------------- |
| `EFI_SUCCESS`           | The requested persistent value is presented and successfully provided in case `Value` buffer isn't NULL.                      |
| `EFI_NOT_FOUND`         | The requested persistent value is not yet populated or supported. GBL will try to initialize it using `WritePersistentValue`. |
| `EFI_BUFFER_TOO_SMALL`  | The provided `Value` buffer is too small. GBL rejects to boot.                                                                |
| `EFI_INVALID_PARAMETER` | Unexpected arguments combination. GBL rejects to boot.                                                                        |

## GBL_EFI_AVB_PROTOCOL.WritePersistentValue()

### Summary

Allows the firmware to write a persistent value for the provided name in a
vendor-specific way.

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI *GBL_EFI_AVB_WRITE_PERSISTENT_VALUE) (
  IN GBL_EFI_AVB_PROTOCOL *Self,
  IN CONST CHAR8 *Name,
  IN UINTN ValueSize,
  IN CONST UINT8 *Value);
```

### Parameters

#### Self

A pointer to the `GBL_EFI_AVB_PROTOCOL` instance.

#### Name

Points to null-terminated UTF-8 name for the persistent value to update.

#### ValueSize

Points to the size of the `Value` to be set. May be `0`, in which case the
corresponding persistent value must be treated as not present after such
operation.

#### Value

Points to a buffer of `ValueSize` bytes containing the value to set.

### Description

GBL initializes `avb.persistent_digest.<partition_name>` persistent values to
support the [persistent digest][pd] `libavb` feature. Additionally, if a
[dm-verity][dmv_error] error occurs, GBL updates the `avb.managed_verity_mode`
persistent value with the current vbmeta digest. This allows detection of HLOS
updates in order to disable EIO mode.

### Status Codes Returned

| Return Code             | Semantics                                                                                      |
| :---------------------- | :--------------------------------------------------------------------------------------------- |
| `EFI_SUCCESS`           | The value for `Name` is successfully updated.                                                  |
| `EFI_NOT_FOUND`         | Updating the value for `Name` isn't supported. GBL rejects to boot.                            |
| `EFI_INVALID_PARAMETER` | The `ValueSize` is too big or any other unexpected arguments combination. GBL rejects to boot. |

## GBL_EFI_AVB_PROTOCOL.HandleVerificationResult()

### Summary

Allows the firmware to handle the verification result in a vendor-specific
manner.

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI *GBL_EFI_AVB_HANDLE_VERIFICATION_RESULT) (
  IN GBL_EFI_AVB_PROTOCOL *Self,
  IN CONST GBL_EFI_AVB_VERIFICATION_RESULT *Result);
```

### Related Definitions

#### GBL_EFI_AVB_BOOT_COLOR_FLAGS

```c
typedef UINT64 GBL_EFI_AVB_BOOT_COLOR_FLAGS;

STATIC CONST GBL_EFI_AVB_BOOT_COLOR_FLAGS GBL_EFI_AVB_BOOT_COLOR_RED = 0x1 << 0;
STATIC CONST GBL_EFI_AVB_BOOT_COLOR_FLAGS GBL_EFI_AVB_BOOT_COLOR_ORANGE = 0x1 << 1;
STATIC CONST GBL_EFI_AVB_BOOT_COLOR_FLAGS GBL_EFI_AVB_BOOT_COLOR_YELLOW = 0x1 << 2;
STATIC CONST GBL_EFI_AVB_BOOT_COLOR_FLAGS GBL_EFI_AVB_BOOT_COLOR_GREEN = 0x1 << 3;
STATIC CONST GBL_EFI_AVB_BOOT_COLOR_FLAGS GBL_EFI_AVB_BOOT_COLOR_RED_EIO = 0x1 << 4;
```

##### GBL_EFI_AVB_BOOT_COLOR_RED

Flag indicating a verification failure, including fatal errors on unlocked
devices and missing required partitions on locked devices. A corresponding
notification [must][boot_flow_red] be shown to inform the user that no valid OS
was detected. Boot cannot proceed.

Note: The dev GBL will attempt to boot using unverified images on an unlocked
device, even after a fatal verification failure and `COLOR_RED` has been
reported to the firmware.

##### GBL_EFI_AVB_BOOT_COLOR_ORANGE

Flag indicating that the device is unlocked (regardless of the verification
result). A corresponding notification [must][boot_flow_orange] be shown to
obtain user confirmation before proceeding with the boot. HLOS functionality may
be limited.

##### GBL_EFI_AVB_BOOT_COLOR_YELLOW

Flag indicating that device is locked and verification passed using a
user-provided custom key. A corresponding notification [must][boot_flow_yellow]
be shown to obtain user confirmation before proceeding with the boot.

##### GBL_EFI_AVB_BOOT_COLOR_GREEN

Flag indicating that device is locked and verification passed. Boot can proceed.

##### GBL_EFI_AVB_BOOT_COLOR_RED_EIO

Flag indicating the device has rebooted due to [dm-verity][dmv_error] hash tree
corruption (detected via [`ReadDeviceStatus`][readdevicestatus]), or this error
occurred on a previous boot and a system update has not been applied since. A
corresponding notification [must][boot_flow_red_eio] be shown to obtain user
confirmation before proceeding with the dialogs for other colors and boot in
degraded mode, allowing the device to receive a future update that resolves the
issue.

#### GBL_EFI_AVB_PROPERTY

```c
typedef struct {
  CONST CHAR8 *BasePartitionName;
  CONST CHAR8 *Key;
  UINTN       ValueSize;
  CONST UINT8 *Value;
} GBL_EFI_AVB_PROPERTY;
```

##### BasePartitionName

A pointer to a null-terminated UTF-8 slotless partition name (e.g `vbmeta` for
`vbmeta_a`).

##### Key

Pointer to a null-terminated UTF-8 string representing the property key name.

##### ValueSize

Size of the provided property `Value` buffer, excluding a null terminator.

##### Value

Points to a buffer containing the property value of `ValueSize` bytes.
Guaranteed to be followed by a null terminator.

#### GBL_EFI_AVB_LOADED_PARTITION

```c
typedef struct {
  CONST CHAR8 *BaseName;
  UINTN       DataSize;
  CONST UINT8 *Data;
} GBL_EFI_AVB_LOADED_PARTITION;
```

##### BaseName

A pointer to a null-terminated UTF-8 slotless partition name (e.g `custom` for
`custom_a`).

##### DataSize

Size of the loaded partition `Data` buffer.

##### Data

Points to a buffer containing the loaded partition data of `DataSize` bytes.

#### GBL_EFI_AVB_VERIFICATION_RESULT

```c
typedef struct {
  GBL_EFI_AVB_BOOT_COLOR_FLAGS       ColorFlags;
  CONST CHAR8                        *Digest;
  UINTN                              NumPartitions;
  CONST GBL_EFI_AVB_LOADED_PARTITION *Partitions;
  UINTN                              NumProperties;
  CONST GBL_EFI_AVB_PROPERTY         *Properties;
  UINT32                             Reserved[8];
} GBL_EFI_AVB_VERIFICATION_RESULT;
```

##### ColorFlags

Represents the verification result using `GBL_EFI_AVB_BOOT_COLOR_FLAGS`. Only
one of the following may be set at a time to indicate the boot state for
firmware to request user confirmation, as required by the boot flow
[documentation][boot_flow]:

1. `GBL_EFI_AVB_BOOT_COLOR_RED`
2. `GBL_EFI_AVB_BOOT_COLOR_ORANGE`
3. `GBL_EFI_AVB_BOOT_COLOR_YELLOW`
4. `GBL_EFI_AVB_BOOT_COLOR_GREEN`

`GBL_EFI_AVB_BOOT_COLOR_RED_EIO` may be set alongside `ORANGE`, `YELLOW` and
`GREEN` colors to indicate that a dm-verity (hash tree) error occurred,
requiring an additional user confirmation [dialog][boot_flow_red_eio].

See the corresponding section above for more details.

##### Digest

Points to null-terminated UTF-8 hex string with the result digest calculated by
the `libavb`.

##### NumPartitions

The number of verified partitions referenced by the `Partitions` array. May be
`0` if verification fails (so `RED` state color).

##### Partitions

Pointer to an array of `NumPartitions` `GBL_EFI_AVB_LOADED_PARTITION` items,
each containing a verified partition content. May be `NULL` if verification
fails (so `RED` state color).

##### NumProperties

The number of properties contained in the `Properties` array. May be `0` if no
properties are present in the partition data or if verification fails (so `RED`
state color).

##### Properties

Pointer to an array of `NumProperties` `GBL_EFI_AVB_PROPERTY` items containing
all AVB properties extracted from `vbmeta` and chained partition footers. May be
`NULL` if no properties are provided or verification fails (so `RED` state
color).

##### Reserved

Reserved for potential future use cases.

### Parameters

#### Self

A pointer to the `GBL_EFI_AVB_PROTOCOL` instance.

#### Result

Verification result state along with corresponding metadata to be handled by the
firmware. See related definitions from above for more details.

### Description

Regardless of the verification result, GBL invokes this method to allow the
firmware to handle it along with the provided metadata. It is intended to be
used for:

1. Update the root of trust along with the device state.
2. Handle anti-tampering mechanisms.
3. Handle data for all partitions loaded by GBL, including device-specific
   partitions requested through
   [`ReadPartitionsToVerify()`][readpartitionstoverify].
4. Display the appropriate UI and obtaining user confirmation for states that
   may affect the device's security guarantees.

Note: The data pointed to by `Result` (including the loaded partitions and
properties buffers) is valid only for the duration of this call and becomes
invalid afterward.

### Status Codes Returned

| Return Code             | Semantics                                                                                          |
| :---------------------- | :------------------------------------------------------------------------------------------------- |
| `EFI_SUCCESS`           | Verification result is successfully handled.                                                       |
| `EFI_INVALID_PARAMETER` | Invalid data is provided by the `Result`. GBL rejects to boot.                                     |
| `EFI_ACCESS_DENIED`     | Failed to update root of trust or other secure world issues occurred. GBL reject the boot attempt. |

## GBL_EFI_AVB_PROTOCOL.WriteLockState()

### Summary

Locks or unlocks the device lock or critical lock.

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI * GBL_EFI_AVB_WRITE_LOCK_STATE)(
    IN GBL_EFI_AVB_PROTOCOL *Self,
    IN GBL_EFI_AVB_LOCK_TYPE Type,
    IN GBL_EFI_AVB_LOCK_STATE State,
);
```

### Related Definitions

#### GBL_EFI_AVB_LOCK_TYPE

```c
enum {
    GBL_EFI_AVB_LOCK_TYPE_DEVICE,
    GBL_EFI_AVB_LOCK_TYPE_CRITICAL,
};
typedef uint8_t GBL_EFI_AVB_LOCK_TYPE;
```

##### GBL_EFI_AVB_LOCK_TYPE_DEVICE

Describes the _Device_ lock. This lock controls access to flashing partitions.

##### GBL_EFI_AVB_LOCK_TYPE_CRITICAL

Describes the _Critical_ lock. This lock controls access to flashing raw block
devices and modifications to partition tables.

Note: the _Critical_ lock is optional. It is an extra safeguard to prevent users
from modifying their device such that it cannot be recovered via fastboot. If a
firmware implementation does not support the _Critical_ lock, calls to
`WriteLockState()` where `Type` is `GBL_EFI_AVB_LOCK_TYPE_CRITICAL` should
return `EFI_UNSUPPORTED`.

#### GBL_EFI_AVB_LOCK_STATE

```c
enum {
    GBL_EFI_AVB_LOCK_STATE_UNLOCKED,
    GBL_EFI_AVB_LOCK_STATE_LOCKED,
};
typedef uint8_t GBL_EFI_AVB_LOCK_STATE;
```

##### GBL_EFI_AVB_LOCK_STATE_UNLOCKED

A lock state in which it is permitted to boot unverified OS images.

##### GBL_EFI_AVB_LOCK_STATE_LOCKED

A lock state indicating that system modifications are prohibited.

### Description

The _DEVICE_ and _CRITICAL_ locks mediate access to system modifications. The
_DEVICE_ lock must be unlocked in order to boot unverified operating systems.

Changing the state of the _DEVICE_ lock MUST be preceded by a factory data
reset. GBL guarantees that changing the _DEVICE_ lock with `WriteLockState()`
will always be immediately preceeded by erasing non-secure partitions and
performing FDR in this order:

1. Use Block I/O protocols to erase all partitions from
   `GBL_EFI_AVB_PROTOCOL.ReadFactoryDataResetPartitions()`
2. `GBL_EFI_AVB_PROTOCOL.FactoryDataReset()`
3. `GBL_EFI_AVB_PROTOCOL.WriteLockState()`

It is security-critical that no user data is allowed to leak across lock state
modifications in either direction. GBL calls `FactoryDataReset()` and
`WriteLockState()` back-to-back, but they will be called from `TPL_APPLICATION`
so are not guaranteed to be atomic if the device could be modifying user data
concurrently (e.g. at a higher TPL or on another core). If there is any chance
of user data modification in-between these calls, the implementation is
reponsible for ensuring another FDR is performed atomically with the lock state
update.

Additionally, it is the responsibility of the implementation to display a
relevant UI dialog and obtain user consent before unlocking the device.

The _CRITICAL_ lock, if provided by the device firmware, is a user safeguard to
prevent rendering a device unusable. When this lock is enabled, it prevents
modifications to raw block devices and partition tables.

Note: Unlocking the _DEVICE_ lock changes the boot color to
[`ORANGE`](#GBL_EFI_AVB_BOOT_COLOR_ORANGE).

Note: The _DEVICE_ and _CRITICAL_ locks are independent. Locking or unlocking
one MUST NOT affect the other. The locks do not gate access for each other
either: if the _CRITICAL_ lock is unlocked but the _DEVICE_ lock is locked,
attempts to flash custom custom kernel images will fail.

### Status Codes Returned

| Return Code             | Semantics                                                                                   |
| :---------------------- | :------------------------------------------------------------------------------------------ |
| `EFI_SUCCESS`           | The lock state was successfully set.                                                        |
| `EFI_INVALID_PARAMETER` | One of _Type_ or _State_ had an invalid value.                                              |
| `EFI_ACCESS_DENIED`     | The device is not unlockable.                                                               |
| `EFI_UNSUPPORTED`       | _Type_ is `GBL_EF_AVB_LOCK_TYPE_CRITICAL` and the firmware does not define a critical lock. |

## GBL_EFI_AVB_PROTOCOL.FactoryDataReset()

### Summary

Performs a factory data reset.

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI *GBL_EFI_AVB_FACTORY_DATA_RESET)(
    IN GBL_EFI_AVB_PROTOCOL *Self
);
```

### Parameters

#### Self

A pointer to the `GBL_EFI_AVB_PROTOCOL` instance.

### Description

Factory Data Reset (FDR) erases all user data from a device, restoring it to a
fresh out-of-box state.

The implementation is responsible for any secure-world interaction necessary to
perform a secure FDR. This typically involves rotating keys in secure storage
such as RPMB to cryptographically erase user data and protect against replay
attacks.

Implementations may choose to also modify non-secure storage during FDR, but
this cannot be security load-bearing - user data must be permanently deleted
regardless of the state of non-secure storage. If GBL erases any non-secure
partitions itself (see
[`ReadFactoryDataResetPartitions()`][readfactorydataresetpartitions]), these
partitions will be erased prior to the call to `FactoryDataReset()`, so that
implementations may re-initialize these partitions with default contents if
desired.

### Status Codes Returned

| Return Code   | Semantics                                             |
| :------------ | :---------------------------------------------------- |
| `EFI_SUCCESS` | FDR completed and user data has been securely erased. |
| Any error     | FDR failed.                                           |

## GBL_EFI_AVB_PROTOCOL.ReadFactoryDataResetPartitions()

### Summary

Provides the set of non-secure-storage partitions that contain user data and
should be tied to a factory data reset (FDR).

### Prototype

```c
typedef
EFI_STATUS
(EFIAPI *GBL_EFI_AVB_READ_FACTORY_DATA_RESET_PARTITIONS)(
    IN GBL_EFI_AVB_PROTOCOL *Self,
    IN OUT UINTN *NumPartitions,
    IN OUT GBL_EFI_AVB_PARTITION_NAME *Partitions

);
```

### Parameters

#### Self

A pointer to the `GBL_EFI_AVB_PROTOCOL` instance.

#### NumPartitions

On input, the number of `GBL_EFI_AVB_PARTITION_NAME` entries available in the
`Partitions` array.

On output, with a return code of

- `EFI_SUCCESS`: the number of `Partitions` filled
- `EFI_BUFFER_TOO_SMALL`: the number of `Partitions` that would be needed
- other: `NumPartitions` will be ignored

#### Partitions

A `NumPartitions`-length array of `GBL_EFI_AVB_PARTITION_NAME` structs to fill.

### Description

The indicated partitions will be linked to factory data reset in two ways:

1. GBL will use Block I/O protocols erase all of these partitions prior to FDR
   while changing the lock state; see [`WriteLockState()`][writelockstate] for
   details.
2. Any fastboot command that modifies these partitions (e.g. `fastboot erase` or
   `fastboot flash`) will trigger a subsequent call to
   [`FactoryDataReset()`][factorydatareset].

This functionality is provided mostly as a developer tool and must not be
security load-bearing, i.e. FDR must not assume or rely on any particular state
of non-secure storage. A common use case is to trigger FDR during `fastboot -w`
so that developers can easily reset their device state.

Implementations may return `EFI_UNSUPPORTED` to use the default partition names:

- `userdata`
- `metadata`

Implementations may also set `NumPartitions` to 0 and return `EFI_SUCCESS` to
disable this functionality.

GBL may cache the result of this function, so a reboot may be required if this
set of partitions needs to be changed.

Note: as of this writing, `fastboot -w` attempts to erase and potentially write
to partitions `userdata`, `metadata`, and `cache`, which means:

- If none of these partitions are provided in this FDR partition list,
  `fastboot -w` will not trigger `FactoryDataReset()`
- If one or more of these partitions are provided in this FDR partition list,
  `fastboot -w` may trigger multiple calls to `FactoryDataReset()`

### Status Codes Returned

| Return Code            | Semantics                                                     |
| :--------------------- | :------------------------------------------------------------ |
| `EFI_SUCCESS`          | `NumPartitions` and the `Partitions` structs have been filled |
| `EFI_BUFFER_TOO_SMALL` | `NumPartitions` was not large enough for all the partitions   |
| `EFI_BAD_BUFFER_SIZE`  | One of the provided `Partitions.NameLen` values was too small |
| `EFI_UNSUPPORTED`      | Use the default [`userdata`, `metadata`] partition names      |

## Status codes returned to `libavb`

Some of the methods across this protocol are initiated by the `libavb`. The
following UEFI error codes are used to communicate results back to the library:

| Return Code             | Semantics                                                                                                                                               |
| :---------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `EFI_SUCCESS`           | Requested operation was successful `libavb::AvbIOResult::AVB_IO_RESULT_OK`                                                                              |
| `EFI_OUT_OF_RESOURCES`  | Unable to allocate memory `libavb::AvbIOResult::AVB_IO_RESULT_ERROR_OOM`                                                                                |
| `EFI_DEVICE_ERROR`      | Underlying hardware (disk or other subsystem) encountered an I/O error `libavb::AvbIOResult::AVB_IO_RESULT_ERROR_IO`                                    |
| `EFI_NOT_FOUND`         | Named persistent value or rollback index does not exist for the corresponding key `libavb::AvbIOResult::AVB_IO_RESULT_ERROR_NO_SUCH_VALUE`              |
| `EFI_END_OF_FILE`       | Range of bytes requested to be read or written is outside the range of the partition `libavb::AvbIOResult::AVB_IO_RESULT_ERROR_RANGE_OUTSIDE_PARTITION` |
| `EFI_INVALID_PARAMETER` | Named persistent value size is not supported or does not match the expected size `libavb::AvbIOResult::AVB_IO_RESULT_ERROR_INVALID_VALUE_SIZE`          |
| `EFI_BUFFER_TOO_SMALL`  | Buffer is too small for the requested operation `libavb::AvbIOResult::AVB_IO_RESULT_ERROR_INSUFFICIENT_SPACE`                                           |
| `EFI_UNSUPPORTED`       | Operation isn't implemented / supported                                                                                                                 |
| Others                  | Treated as `libavb::AvbIOResult::AVB_IO_RESULT_ERROR_IO`                                                                                                |

[readpartitionstoverify]: #gbl_efi_avb_protocolreadpartitionstoverify
[readdevicestatus]: #gbl_efi_avb_protocolreaddevicestatus
[handleverificationresult]: #gbl_efi_avb_protocolhandleverificationresult
[protocolwriterollbackindex]: #gbl_efi_avb_protocolwriterollbackindex
[validatevbmetapublickey]: #gbl_efi_avb_protocolvalidatevbmetapublickey
[readrollbackindex]: #gbl_efi_avb_protocolreadrollbackindex
[writerollbackindex]: #gbl_efi_avb_protocolwriterollbackindex
[readpersistentvalue]: #gbl_efi_avb_protocolreadpersistentvalue
[writepersistentvalue]: #gbl_efi_avb_protocolwritepersistentvalue
[handleverificationresult]: #gbl_efi_avb_protocolhandleverificationresult
[writelockstate]: #gbl_efi_avb_protocolwritelockstate
[factorydatareset]: #gbl_efi_avb_protocolfactorydatareset
[readfactorydataresetpartitions]:
  #gbl_efi_avb_protocolreadfactorydataresetpartitions
[avb]: https://source.android.com/docs/security/features/verifiedboot/avb
[unlocked]:
  https://android.googlesource.com/platform/external/avb/+/refs/heads/main/README.md#locked-and-unlocked-mode
[oem_unlocking]:
  https://source.android.com/docs/core/architecture/bootloader/locking_unlocking
[dmv_error]:
  https://android.googlesource.com/platform/external/avb/+/master/README.md#handling-dm_verity-errors
[rp]:
  https://android.googlesource.com/platform/external/avb/+/android16-release/README.md#rollback-protection
[update_ri]:
  https://android.googlesource.com/platform/external/avb/+/android16-release/README.md#updating-stored-rollback-indexes
[pd]:
  https://android.googlesource.com/platform/external/avb/+/android16-release/README.md#persistent-digests
[boot_flow]:
  https://source.android.com/docs/security/features/verifiedboot/boot-flow
[boot_flow_red]:
  https://source.android.com/docs/security/features/verifiedboot/boot-flow#no-valid-os-found
[boot_flow_orange]:
  https://source.android.com/docs/security/features/verifiedboot/boot-flow#unlocked-devices
[boot_flow_yellow]:
  https://source.android.com/docs/security/features/verifiedboot/boot-flow#locked-devices-with-custom-root-of-trust
[boot_flow_red_eio]:
  https://source.android.com/docs/security/features/verifiedboot/boot-flow#dm-verity-corruption
