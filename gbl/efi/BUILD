# Copyright (C) 2023 The Android Open Source Project
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.

load("@bazel_skylib//rules:native_binary.bzl", "native_test")
load("@gbl//toolchain:gbl_toolchain.bzl", "build_with_platform", "dev_test", "extract_pdb_file", "rename_output")
load("@gbl//toolchain:gbl_workspace_util.bzl", "ANDROID_RUST_LINTS")
load("@gbl//toolchain:licenses.bzl", "check_licenses")
load("@gbl_config//:variables.bzl", "BUILD_NUMBER")
load("@gbl_llvm_prebuilts//:info.bzl", "gbl_llvm_tool_path")
load("@rules_cc//cc:defs.bzl", "cc_library")
load("@rules_license//sample_reports:licenses_used.bzl", "licenses_used")
load("@rules_pkg//pkg:install.bzl", "pkg_install")
load("@rules_pkg//pkg:mappings.bzl", "pkg_files", "strip_prefix")
load("@rules_pkg//pkg:zip.bzl", "pkg_zip")
load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

package(
    default_applicable_licenses = ["@gbl//:gbl_license"],
    default_visibility = ["//visibility:public"],
)

filegroup(
    name = "libgbl_efi_prod_files",
    srcs = glob(
        ["src/**/*.rs"],
        exclude = ["src/fuchsia_boot.rs"],
    ),
)

filegroup(
    name = "libgbl_efi_dev_files",
    srcs = glob(["src/**/*.rs"]),
)

rust_library(
    name = "libgbl_efi",
    srcs = select({
        "@gbl//toolchain:dev": [":libgbl_efi_dev_files"],
        "@gbl//toolchain:prod": [":libgbl_efi_prod_files"],
    }),
    crate_name = "gbl_efi",
    edition = "2024",
    proc_macro_deps = ["@gbl//libprofile:libprofile_macros"],
    rustc_flags = ANDROID_RUST_LINTS,
    deps = [
        "@arrayvec",
        "@avb",
        "@bytes",
        "@cfg_if",
        "@gbl//libasync",
        "@gbl//libasync:cyclic_executor",
        "@gbl//libboot",
        "@gbl//libbuild_number",
        "@gbl//libefi",
        "@gbl//libefi_types",
        "@gbl//liberror",
        "@gbl//libfastboot",
        "@gbl//libfdt",
        "@gbl//libgbl",
        "@gbl//libprofile",
        "@gbl//libsafemath",
        "@gbl//libstorage",
        "@gbl//libtrace",
        "@gbl//libutils",
        "@spin",
        "@static_assertions",
        "@uuid",
        "@zerocopy",
    ] + select({
        "@gbl//toolchain:dev": [
            "@gbl//protocol_integration:libprotocol_test",
            "@smoltcp",
            "@zbi",
        ],
        "@gbl//toolchain:prod": [],
    }),
)

rust_test(
    name = "test",
    compile_data = [
        "@gbl//libfdt/test/data:all",
    ],
    crate = ":libgbl_efi",
    # TODO(b/355436086): mock out the rest of the libefi APIs and
    # remove dead-code; for now it would require a lot of invasive
    # code changes to selectively disable things on tests so this
    # is worth it to keep things more readable.
    rustc_flags = ANDROID_RUST_LINTS + [
        "-A",
        "dead-code",
    ],
    deps = [
        "@gbl//libefi:mocks",
        "@mockall",
    ],
)

dev_test(
    name = "test_dev",
    target = ":test",
)

APP_NAME = select({
    "@gbl//toolchain:gbl_rust_elf_riscv64": "gbl_riscv64",
    "@gbl//toolchain:gbl_rust_uefi_x86_64": "gbl_x86_64",
    "@gbl//toolchain:gbl_rust_uefi_aarch64": "gbl_aarch64",
    "//conditions:default": "gbl_unknown",
}) + "_" + select({
    "@gbl//toolchain:dev": "dev",
    "@gbl//toolchain:prod": "prod",
    "//conditions:default": "unknown",
}) + select({
    "@gbl//toolchain:uefi_debug": "_debug",
    "//conditions:default": "",
})

# rust_binary() wants to link against a malloc implementation, and will provide
# a default of `@@bazel_tools//tools/cpp:malloc` if not explicitly specified. It
# doesn't have any effect on our EFI application since we provide our own Rust
# allocator and never call down into malloc(), but linking it in would mean we
# have to figure out licensing so we instead just give a no-op library.
cc_library(
    name = "no_op_malloc",
)

# The UEFI application target.
#
# Almost all logic should be in the libgbl_efi target; this contains only the
# things that would prevent unittesting such as global allocation hooks or
# target-specific compiler dependencies.
rust_binary(
    name = "app",
    srcs = glob(["app/**/*.rs"]),
    binary_name = APP_NAME,
    linker_script = select(
        {
            "@gbl//toolchain:gbl_rust_elf_riscv64": "@gbl//efi/arch/riscv64:riscv64_efi.lds",
            "//conditions:default": None,
        },
    ),
    malloc = ":no_op_malloc",
    rustc_flags = ANDROID_RUST_LINTS + [
        "-C",
        "panic=abort",
    ],
    deps = [
        ":libgbl_efi",
        "@avb//:libavb_c_sha_staticlib",
        "@boringssl//:libcrypto_c_baremetal_static",
        "@cfg_if",
        "@gbl//libavb:sysdeps",
        "@gbl//libboringssl:sysdeps",
        "@gbl//libefi",
        "@gbl//libefi_types",
        "@gbl//libgbl",
        "@gbl//libstack",
    ] + select(
        {
            "@gbl//toolchain:gbl_rust_elf_riscv64": [
                "@gbl//efi/arch/riscv64:efi_arch_deps_riscv64",
            ],
            "@gbl//toolchain:gbl_rust_uefi_aarch64": [
                "@gbl//efi/arch/aarch64:efi_arch_deps_aarch64",
            ],
            "//conditions:default": [],
        },
    ),
)

extract_pdb_file(
    name = "app_pdb",
    target = ":app",
)

genrule(
    name = "gbl_efi",
    srcs = [":app"],
    outs = ["gbl.efi"],
    cmd = select(
        {
            # For RISCV target, existing toolchain can only generate ELF format image.
            # The current solution is to manually add a PE/COFF header at image
            # start and use objcopy to remove the ELF header to make it a PE/COFF image.
            # The following expands to:
            #
            # `llvm-objcopy <elf image> -O binary <efi image>`
            "@gbl//toolchain:gbl_rust_elf_riscv64": """
{} -O binary $(location @gbl//efi:app) $(OUTS)
        """.format(
                gbl_llvm_tool_path("llvm-objcopy"),
            ),
            "//conditions:default": "cp $(SRCS) $(OUTS)",
        },
    ),
)

# Add host tests to verify that our relocation should work properly on RISC-V.
#
# This is done by exposing RISC-V build targets for the original ELF ":app"
# image and the modified PE/COFF ":gbl_efi" image, and then defining host tests
# to run `elf_static_relocation_checker` on them.
build_with_platform(
    name = "riscv64_app_dev",
    platform = "@gbl//toolchain:gbl_elf_riscv64_dev",
    deps = [":app"],
)

build_with_platform(
    name = "riscv64_app_prod",
    platform = "@gbl//toolchain:gbl_elf_riscv64_prod",
    deps = [":app"],
)

build_with_platform(
    name = "riscv64_gbl_efi_dev",
    platform = "@gbl//toolchain:gbl_elf_riscv64_dev",
    deps = [":gbl_efi"],
)

build_with_platform(
    name = "riscv64_gbl_efi_prod",
    platform = "@gbl//toolchain:gbl_elf_riscv64_prod",
    deps = [":gbl_efi"],
)

native_test(
    name = "riscv_elf_static_relocation_test",
    src = "@gbl//libelf:elf_static_relocation_checker",
    args = [
        "$(location :riscv64_app_prod)",
        "$(location :riscv64_gbl_efi_prod)",
    ],
    data = [
        ":riscv64_app_prod",
        ":riscv64_gbl_efi_prod",
    ],
)

native_test(
    name = "riscv_elf_static_relocation_test_dev",
    src = "@gbl//libelf:elf_static_relocation_checker",
    args = [
        "$(location :riscv64_app_dev)",
        "$(location :riscv64_gbl_efi_dev)",
    ],
    data = [
        ":riscv64_app_dev",
        ":riscv64_gbl_efi_dev",
    ],
)

genrule(
    name = "gbl_efi_testkey",
    srcs = [":gbl_efi"],
    outs = ["testkey_signed/gbl.efi"],
    cmd = "$(location @gbl//signtool:gblsigntool_py) sign $(SRCS) -o $(OUTS)" +
          " --avbtool_args '--key $(location @gbl//signtool/testkeys:testkey_RSA4096)'" +
          " --avbtool_args '--algorithm SHA256_RSA4096'" +
          " --avbtool_args '--prop testkey:true'",
    tools = [
        "@gbl//signtool:gblsigntool_py",
        "@gbl//signtool/testkeys:testkey_RSA4096",
    ],
)

# Uses standard output name.
#
# `APP_NAME` contains `select` expression and can only be evaluated in rules.
rename_output(
    name = "gbl_signed",
    out = APP_NAME + ".efi",
    target = ":gbl_efi_testkey",
)

build_with_platform(
    name = "x86_64_dev",
    platform = "@gbl//toolchain:gbl_uefi_x86_64_dev",
    deps = [":gbl_signed"],
)

build_with_platform(
    name = "x86_64_dev_pdb",
    platform = "@gbl//toolchain:gbl_uefi_x86_64_dev",
    deps = [":app_pdb"],
)

build_with_platform(
    name = "x86_64_prod",
    platform = "@gbl//toolchain:gbl_uefi_x86_64_prod",
    deps = [":gbl_signed"],
)

build_with_platform(
    name = "x86_64_prod_pdb",
    platform = "@gbl//toolchain:gbl_uefi_x86_64_prod",
    deps = [":app_pdb"],
)

build_with_platform(
    name = "x86_64_debug_dev",
    mode = "dbg",
    platform = "@gbl//toolchain:gbl_uefi_x86_64_debug_dev",
    deps = [":gbl_signed"],
)

build_with_platform(
    name = "x86_64_debug_prod",
    mode = "dbg",
    platform = "@gbl//toolchain:gbl_uefi_x86_64_debug_prod",
    deps = [":gbl_signed"],
)

build_with_platform(
    name = "aarch64_dev",
    platform = "@gbl//toolchain:gbl_uefi_aarch64_dev",
    deps = [":gbl_signed"],
)

build_with_platform(
    name = "aarch64_dev_pdb",
    platform = "@gbl//toolchain:gbl_uefi_aarch64_dev",
    deps = [":app_pdb"],
)

build_with_platform(
    name = "aarch64_prod",
    platform = "@gbl//toolchain:gbl_uefi_aarch64_prod",
    deps = [":gbl_signed"],
)

build_with_platform(
    name = "aarch64_prod_pdb",
    platform = "@gbl//toolchain:gbl_uefi_aarch64_prod",
    deps = [":app_pdb"],
)

build_with_platform(
    name = "aarch64_debug_dev",
    mode = "dbg",
    platform = "@gbl//toolchain:gbl_uefi_aarch64_debug_dev",
    deps = [":gbl_signed"],
)

build_with_platform(
    name = "aarch64_debug_prod",
    mode = "dbg",
    platform = "@gbl//toolchain:gbl_uefi_aarch64_debug_prod",
    deps = [":gbl_signed"],
)

build_with_platform(
    name = "riscv64_dev",
    platform = "@gbl//toolchain:gbl_elf_riscv64_dev",
    deps = [":gbl_signed"],
)

build_with_platform(
    name = "riscv64_prod",
    platform = "@gbl//toolchain:gbl_elf_riscv64_prod",
    deps = [":gbl_signed"],
)

# Our infra tests currently fetch GBL binaries from these paths:
# * gbl_aarch64.efi
# * gbl_riscv64.efi
# * gbl_x86_64.efi
# For now copy the "dev" build to these paths so the tests can find them; once
# we modify the tests to fetch a variant expicitly we can remove these copies.
genrule(
    name = "copies_for_tests",
    srcs = [
        ":aarch64_dev",
        ":riscv64_dev",
        ":x86_64_dev",
    ],
    outs = [
        "gbl_aarch64.efi",
        "gbl_riscv64.efi",
        "gbl_x86_64.efi",
    ],
    # https://bazel.build/reference/be/general#general-advice says not to
    # create symlinks in genrules, so we do a full copy here. The images are
    # small enough that it's fine either way.
    cmd = """
        cp $(location :aarch64_dev) $(RULEDIR)/gbl_aarch64.efi
        cp $(location :riscv64_dev) $(RULEDIR)/gbl_riscv64.efi
        cp $(location :x86_64_dev) $(RULEDIR)/gbl_x86_64.efi
    """,
)

filegroup(
    name = "all_platforms",
    srcs = [
        ":aarch64_dev",
        ":aarch64_dev_pdb",
        ":aarch64_prod",
        ":aarch64_prod_pdb",
        ":copies_for_tests",
        ":riscv64_dev",
        ":riscv64_prod",
        ":x86_64_dev",
        ":x86_64_dev_pdb",
        ":x86_64_prod",
        ":x86_64_prod_pdb",
    ],
)

# Collects all licenses used by the GBL EFI application & its dependencies.
#
# `licenses_used` is a sample implementation provided by rules_license, which
# outputs a JSON file mapping the build targets to their licenses. We could
# write our own rule here if we need some additional functionality, but it's
# a little complicated so using the existing one for now is simpler.
#
# This currently grabs all licenses used, but we could split into smaller
# scopes if we want to provide separate licenses only for particular targets
# (e.g. ARM prod build).
licenses_used(
    name = "all_platforms_licenses",
    out = "license_map.json",
    deps = [":all_platforms"],
)

# Build-time check that all components specify a license.
check_licenses(
    name = "check_all_licenses",
    deps = [":all_platforms"],
)

filegroup(
    name = "all_platforms_prod",
    srcs = [
        ":aarch64_prod",
        ":x86_64_prod",
    ],
)

pkg_zip(
    name = "gbl_efi_prod_zip",
    srcs = [":all_platforms_prod"],
    out = "gbl-img-{}.zip".format(BUILD_NUMBER),
    visibility = ["//visibility:private"],
)

pkg_files(
    name = "gbl_efi_dist_files",
    srcs = [
        ":all_platforms",
        ":all_platforms_licenses",
        ":gbl_efi_prod_zip",
    ],
    strip_prefix = strip_prefix.files_only(),
    visibility = ["//visibility:private"],
)

pkg_install(
    name = "gbl_efi_dist",
    srcs = [
        ":gbl_efi_dist_files",
        "//signtool:gblsigntool_dist_files",
    ],
    destdir = "out/gbl_efi/",
)
