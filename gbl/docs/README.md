# GBL Documentations

Documentations for firmware developers who are writing UEFI firmware for GBL.

## Overview

List of EFI protocols used by GBL can be found [here](./efi_protocols.md).

## Formatting

We advise running `mdformat` with `80` line wrap width.

```sh
mdformat --wrap 80 <file.md>
```

For Google developers running the internal version of `mdformat` (go/mdformat),
execute with `--compatibility` to disable Google-specific markdown features.

```sh
mdformat --compatibility <file.md>
```
