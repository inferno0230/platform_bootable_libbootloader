# Test Images

## testkey_*

The `*.pem` files are the libavb test keys. The raw key in binary format is
generated via:

```shell
../../../../../external/avb/avbtool.py extract_public_key \
    --key testkey_rsa4096.pub.pem \
    --output testkey_rsa4096_pub.bin
```

## zircon_*.bin

The `zircon_*.bin` files can be taken from any Fuchsia build; the contents are
mostly irrelevant, it just needs to be a valid ZBI.

## zircon_a.vbmeta

We sign the image manually here rather than taking a vbmeta from the build so
we can be sure we're using our local avb test keys. To generate a vbmeta image
signing `zircon_a.bin`:

```shell
$ ../../../../../external/avb/avbtool.py add_hash_footer \
    --dynamic_partition_size \
    --do_not_append_vbmeta_image \
    --partition_name zircon_a \
    --image zircon_a.bin \
    --output_vbmeta_image zircon_a.hash_descriptor.bin

$ ../../../../../external/avb/avbtool.py make_vbmeta_image \
    --key testkey_rsa4096.pem \
    --algorithm SHA512_RSA4096 \
    --include_descriptors_from_image zircon_a.hash_descriptor.bin \
    --output zircon_a.vbmeta

$ rm zircon_a.hash_descriptor.bin
```
