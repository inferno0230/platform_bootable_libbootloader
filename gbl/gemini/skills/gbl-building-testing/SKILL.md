---
name: gbl-building-testing
description:
  Commands and paths for building EFI applications and running tests in the GBL
  project.
---

# Skill: GBL Building and Testing

The GBL build script is at `bootable/libbootloader/gbl/bazel.sh` relative to the
repo root.

## Building the EFI application

```bash
bootable/libbootloader/gbl/bazel.sh run //bootable/libbootloader:gbl_efi_dist
```

## Running unit tests

```bash
bootable/libbootloader/gbl/bazel.sh test @gbl//tests
```
