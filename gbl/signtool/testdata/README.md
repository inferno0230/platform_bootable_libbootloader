## Manually generated test data to verify GBL signtool

### gbl_aarch64_prod.efi

GBL EFI app built by the GBL build system. AVB hash footer is added using GBL test keys, then re-signed with unittest keys during test execution.

### gbl_aarch64_prod_uefi_signed.efi

The same as `gbl_aarch64_prod.efi` but signed with COFF signature on top:

```
sbsign --key testkey_RSA4096.pem --cert testkey_RSA4096.crt --output gbl_aarch64_prod_uefi_signed.efi gbl_aarch64_prod.efi
```

### efisp.partition

Dumped `efisp` partition after flashing `gbl_aarch64_prod_uefi_signed.efi`. Hash footer must be at
the end of the partition (guaranteed by the `fastboot` tool):

```
adb pull /dev/block/by-name/efisp efisp
```
