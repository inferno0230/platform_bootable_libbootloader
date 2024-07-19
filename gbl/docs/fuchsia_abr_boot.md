# Fuchsia A/B/R Booting

Fuchsia uses a 3-slot switching scheme known as A/B/R boot. It consists of an A
slot, B slot and a Recovery slot. Each slot always has its owned copy of ZBI
kernel and AVB metadata, and may also optionally include a copy the GBL image,
which is known as firmware A/B/R. Firmware A/B/R is highly recommended for
production devices. However the bootflow and requirement on vendor firmware are
different and detailed as follows.

## A/B/R without GBL

The device is required to provide the following GPT partitions for hosting the
slot images.

|Name| Description | Recommended Size |
| ----------- | ----------- | ----------- |
| gbl | Stores the GBL UEFI application |4MB|
| zircon_a | Stores the A slot ZBI kernel |64MB+|
| zircon_a | Stores the A slot ZBI kernel |64MB+|
| zircon_b | Stores the B slot ZBI kernel |64MB+|
| zircon_r | Stores the R slot ZBI kernel |128MB+|
| vbmeta_a | Stores the A slot AVB verified boot metadata |64KB|
| vbmeta_b | Stores the B slot AVB verified boot metadata |64KB|
| vbmeta_r | Stores the R slot AVB verified boot metadata |64KB|

Note: Other partitions that are commonly needed such as `fvm` and `factory` are
not listed as they are not involved in the A/B/R boot process in the bootloader
stage.

The `durable_boot` partition stores the A/B/R metadata defined and managed by
GBL/Fuchsia. It contains information such as priority, bootability, retry
counter, oneshot-recovery flag, which are used for determining active slot.
The overall boot flow is shown as follows:

```
                         A/B/R slot selection   |--> zircon_a
vendor firmware --> gbl ----------------------> |--> zircon_b
                                                |--> zircon_r
```

In this boot flow, vendor firmware loads and boots GBL from the `gbl`
partition. GBL will be responsible for selecting the active A/B/R slot,
updating A/B/R metdata and booting.

## A/B/R with GBL

The device is required to provide the following GPT partitions.

|Name| Description | Recommended Size |
| ----------- | ----------- | ----------- |
| durable_boot | Stores the A/B/R metadata | 4KB-1MB|
| gbl_a | Stores the A slot GBL UEFI application |4MB|
| gbl_b | Stores the B slot GBL UEFI application |4MB|
| gbl_r | Stores the R slot GBL UEFI application |4MB|
| zircon_a | Stores the A slot ZBI kernel |64MB+|
| zircon_b | Stores the B slot ZBI kernel |64MB+|
| zircon_r | Stores the R slot ZBI kernel |128MB+|
| vbmeta_a | Stores the A slot AVB verified boot metadata |64KB|
| vbmeta_b | Stores the B slot AVB verified boot metadata |64KB|
| vbmeta_r | Stores the R slot AVB verified boot metadata |64KB|

The overall boot flow is shown as follows:

```
                 A/B/R slot selection   |--> gbl_a --> zircon_a
vendor firmware ----------------------> |--> gbl_b --> zircon_b
                                        |--> gbl_r --> zircon_r
```

In this boot flow, vendor firmware is responsible for selecting the active GBL
slot to boot. [`gbl/libabr`](../libabr/BUILD) provides a reference
implementation of the A/B/R slot logic. It can be built into a rust or C static
library. Vendor firmware should use the `get_boot_slot()` rust API or
`AbrGetBootSlot()` C API for selecting the GBL slot to boot. GBL assumes
storage is writable, thus the `update_metadata` argument should always be set
to `true`. If the selected GBL slot is invalid or failed to be booted. The
device should reboot (assuming transient error can happen). The API internally
updates slot retry counter. Thus truly invalid slot will eventually be marked
unbootable. The firmware should also implement the UEFI interface
`GBL_SLOT_PROTOCOL.GetCurrentSlot()`, which will inform GBL of its slot. If the
interface is not implemented, GBL assumes A/B/R without GBL. GBL will simply
boots the same kernel slot in this flow. If A/B/R metdata is modified during
the GBL stage (i.e. `fastboot set_active`), it will trigger a reboot.
