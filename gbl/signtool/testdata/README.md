## Manually generated test data to verify GBL signtool

### gbl_aarch64_prod.efi

GBL EFI app with AVB hash footer signed by unittest keys:

```
./tools/bazel run @@gbl//signtool:gblsigntool_py -- sign -o gbl_aarch64_prod_signed.efi --avbtool_args "--key $(pwd)/bootable/libbootloader/gbl/signtool/testdata/testkey_RSA4096_pub.pem" $(pwd)/out/gbl_efi/gbl_aarch64_prod.efi
```

### gbl_aarch64_prod_uefi_signed.efi

GBL EFI app with both COFF signature and AVB hash footer signed by unittest keys:

```
./tools/bazel run @@gbl//signtool:gblsigntool_py -- sign -o gbl_aarch64_prod_signed.efi --avbtool_args "--key $(pwd)/bootable/libbootloader/gbl/signtool/testdata/testkey_RSA4096_pub.pem" $(pwd)/out/gbl_efi/gbl_aarch64_prod.efi
sbsign --key testkey_RSA4096.pem --cert testkey_RSA4096.crt --output gbl_aarch64_prod_uefi_signed.efi gbl_aarch64_prod.efi
```

### efisp.partition

Dumped `efisp` partition after flashing `gbl_aarch64_prod_uefi_signed.efi`. Hash footer must be at
the end of the partition (guaranteed by the `fastboot` tool):

```
adb pull /dev/block/by-name/efisp efisp
```
