# Fuchsia A/B/R Booting

Fuchsia uses a 3-slot switching scheme known as A/B/R. It consists of an A slot,
B slot and a Recovery slot. Each slot has its own copy of GBL, ZBI kernel and
AVB metadata. A Fuchsia device is required to provide the following GPT
partitions for hosting the slot images.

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

Note: Other partitions that are commonly needed such as `fvm` and `factory` are
not listed as they are not involved in the A/B/R boot process in the bootloader
stage.

The `durable_boot` partition stores the A/B/R metadata defined and managed by
GBL/Fuchsia. It contains information such as priority, bootability, retry
counter, oneshot-recovery flag, which are used for determining active slot.
The overall A/B/R boot flow is shown as follows:
```
                 A/B/R slot selection   |--> gbl_a --> zircon_a
vendor firmware ----------------------> |--> gbl_b --> zircon_b
                                        |--> gbl_r --> zircon_r
```
When booting, vendor firmware should select the active GBL slot according to the
A/B/R metadata on disk.
[`gbl/libabr/shared/get_active_gbl_slot.c`](../libabr/shared/get_active_gbl_slot.c)
gives a reference implementation of the slot selection logic. The logic
doesn't modify metadata and therefore only needs read access to storage. It is
recommended that vendor firmware reuse the code directly. Before booting
Fuchsia, GBL will verify that the active slot is the same as the booted GBL
slot. If the they don't match, GBL will trigger a reboot. This can be the case
when A/B/R metadata is modified during Fastboot (i.e. `fastboot set_active`) in
the GBL stage. Otherwise, GBL will perform necessary update of the metadata and
proceed to boot Fuchsia.
