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

"""
This file contains rules and logic for setting up GBL workspace dependencies in the AOSP
u-boot-mainline branch.
"""

load("@gbl//toolchain:gbl_workspace_util.bzl", "android_rust_prebuilts", "gbl_llvm_prebuilts")
load("@kernel_toolchain_info//:dict.bzl", "CLANG_VERSION")

def define_gbl_workspace(name = None):
    """Set up worksapce dependencies for GBL

    Dependencies are checked out during "repo init". The rule simply maps them to the correct repo
    names.

    Args:
        name (String): Placeholder for buildifier check.
    """
    native.local_repository(
        name = "rules_rust",
        path = "external/bazelbuild-rules_rust",
    )

    native.new_local_repository(
        name = "rules_rust_tinyjson",
        path = "external/rust/crates/tinyjson",
        build_file = "@rules_rust//util/process_wrapper:BUILD.tinyjson.bazel",
    )

    native.new_local_repository(
        name = "llvm_linux_x86_64_prebuilts",
        path = "prebuilts/clang/host/linux-x86/clang-{}".format(CLANG_VERSION),
        build_file_content = "",
    )

    native.new_local_repository(
        name = "linux_x86_64_sysroot",
        path = "build/kernel/build-tools",
        build_file_content = "",
    )

    android_rust_prebuilts(
        name = "rust_prebuilts",
        path = "prebuilts/rust/",
        build_file = "@gbl//toolchain:BUILD.android_rust_prebuilts.bazel",
    )

    native.new_local_repository(
        name = "bindgen",
        path = "prebuilts/clang-tools/linux-x86/bin",
        build_file_content = """exports_files(["bindgen"])""",
    )

    native.new_local_repository(
        name = "elfutils",
        path = "external/elfutils",
        build_file_content = """
cc_library(
    name = "elf_type_header",
    hdrs = ["libelf/elf.h"],
    visibility = ["//visibility:public"],
)
""",
    )

    # Following are third party rust crates dependencies.

    native.new_local_repository(
        name = "bitflags",
        path = "external/rust/crates/bitflags",
        build_file = "@gbl//android_external_rust_crates:BUILD.bitflags.bazel",
    )

    native.new_local_repository(
        name = "byteorder",
        path = "external/rust/crates/byteorder",
        build_file = "@gbl//android_external_rust_crates:BUILD.byteorder.bazel",
    )

    native.new_local_repository(
        name = "cfg-if",
        path = "external/rust/crates/cfg-if",
        build_file = "@gbl//android_external_rust_crates:BUILD.cfg-if.bazel",
    )

    native.new_local_repository(
        name = "crc32fast",
        path = "external/rust/crates/crc32fast",
        build_file = "@gbl//android_external_rust_crates:BUILD.crc32fast.bazel",
    )

    native.new_local_repository(
        name = "hex",
        path = "external/rust/crates/hex",
        build_file = "@gbl//android_external_rust_crates:BUILD.hex.bazel",
    )

    native.new_local_repository(
        name = "proc-macro2",
        path = "external/rust/crates/proc-macro2",
        build_file = "@gbl//android_external_rust_crates:BUILD.proc-macro2.bazel",
    )

    native.new_local_repository(
        name = "quote",
        path = "external/rust/crates/quote",
        build_file = "@gbl//android_external_rust_crates:BUILD.quote.bazel",
    )

    native.new_local_repository(
        name = "syn",
        path = "external/rust/crates/syn",
        build_file = "@gbl//android_external_rust_crates:BUILD.syn.bazel",
    )

    native.new_local_repository(
        name = "unicode-ident",
        path = "external/rust/crates/unicode-ident",
        build_file = "@gbl//android_external_rust_crates:BUILD.unicode-ident.bazel",
    )

    native.new_local_repository(
        name = "zerocopy",
        path = "external/rust/crates/zerocopy",
        build_file = "@gbl//android_external_rust_crates:BUILD.zerocopy.bazel",
    )

    native.new_local_repository(
        name = "zerocopy-derive",
        path = "external/rust/crates/zerocopy-derive",
        build_file = "@gbl//android_external_rust_crates:BUILD.zerocopy-derive.bazel",
    )

    # Set up a repo to export LLVM tool/library/header/sysroot paths
    gbl_llvm_prebuilts(name = "gbl_llvm_prebuilts")

    # We don't register GBL toolchains here because they will be masked by toolchains from
    # `build/kleaf//:` as they are registered earlier. Instead, we will pass GBL toolchains via
    # bazel commandline argument "--extra_toolchains=@gbl//toolchain:all" when building GBL
    # targets, which allows them to be evaluated first during toolchain resolution.
