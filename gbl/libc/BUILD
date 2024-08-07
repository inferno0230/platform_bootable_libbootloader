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

load("@gbl//toolchain:gbl_workspace_util.bzl", "ANDROID_RUST_LINTS")
load("@rules_rust//rust:defs.bzl", "rust_library")

package(
    default_visibility = ["//visibility:public"],
)

rust_library(
    name = "libc",
    srcs = [
        "src/lib.rs",
    ],
    crate_name = "libc",
    edition = "2021",
    rustc_flags = ANDROID_RUST_LINTS,
    deps = [
        ":libc_internal",
    ] + select({
        # exposed malloc and free breaks rust testing framework, so not include it for the
        # host toolchain
        "@gbl//toolchain:gbl_rust_host_x86_64": [":libc_noop_allocation"],
        "//conditions:default": [":libc_allocation"],
    }),
)

rust_library(
    name = "libc_allocation",
    srcs = [
        "src/allocation.rs",
    ],
    edition = "2021",
    rustc_flags = ANDROID_RUST_LINTS,
    deps = [
        ":libc_internal",
    ],
)

rust_library(
    name = "libc_noop_allocation",
    srcs = [
        "src/noop_allocation.rs",
    ],
    crate_name = "libc_allocation",
    edition = "2021",
    rustc_flags = ANDROID_RUST_LINTS,
)

rust_library(
    name = "libc_internal",
    srcs = [
        "src/libc.rs",
    ],
    edition = "2021",
    rustc_flags = ANDROID_RUST_LINTS,
    deps = ["@gbl//libsafemath"],
)

cc_library(
    name = "headers",
    hdrs = [
        "include/debug.h",
        "include/inttypes.h",
        "include/stdio.h",
        "include/stdlib.h",
        "include/string.h",
        "include/sys/types.h",
    ],
    includes = ["include"],
)
