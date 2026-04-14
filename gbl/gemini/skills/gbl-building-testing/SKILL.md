---
name: gbl-building-testing
description: Commands and paths for building EFI applications and running tests in the GBL project.
---

# Skill: GBL Building and Testing

Use the following Bazel commands to compile and test GBL. Ensure you execute the correct command based on your current working directory.

## Build All EFI Applications

*   **From Monorepo Root:**
    ```bash
    ./tools/bazel run //bootable/libbootloader:gbl_efi_dist
    ```
*   **From GBL Project (`bootable/libbootloader/gbl`):**
    ```bash
    ./bazel.sh run //bootable/libbootloader:gbl_efi_dist
    ```

## Run All Unit Tests

*   **From Monorepo Root:**
    ```bash
    ./tools/bazel test @gbl//tests
    ```
*   **From GBL Project (`bootable/libbootloader/gbl`):**
    ```bash
    ./bazel.sh test @gbl//tests
    ```