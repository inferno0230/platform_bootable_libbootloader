# Copyright (C) 2024 The Android Open Source Project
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
load("@rules_rust//bindgen:defs.bzl", "rust_bindgen")
load("@rules_rust//rust:defs.bzl", "rust_library", "rust_static_library", "rust_test")

package(
    default_visibility = ["//visibility:public"],
)

CUSTOM_DERIVES = "AsBytes,FromBytes,FromZeroes"

rust_bindgen(
    name = "shared_bindgen",
    bindgen_flags = [
        "--ctypes-prefix",
        "core::ffi",
        "--use-core",
        "--no-layout-tests",
        "--with-derive-partialeq",
        "--with-derive-custom-struct=.*={}".format(CUSTOM_DERIVES),
        "--raw-line",
        """
#![allow(non_camel_case_types)]
#![allow(non_snake_case)]
#![cfg_attr(not(test), no_std)]
use zerocopy::{AsBytes, FromBytes, FromZeroes};""",
    ],
    cc_lib = "@gbl//libabr/shared",
    header = "@gbl//libabr/shared:include/abr_metadata.h",
)

rust_library(
    name = "shared_defs",
    srcs = [":shared_bindgen"],
    crate_root = ":shared_bindgen",
    edition = "2021",
    deps = ["@zerocopy"],
)

rust_library(
    name = "libabr",
    srcs = ["src/lib.rs"],
    crate_name = "abr",
    edition = "2021",
    rustc_flags = ANDROID_RUST_LINTS,
    deps = [
        ":shared_defs",
        "@gbl//libabr/shared:shared_c_static",
    ],
)

rust_test(
    name = "libabr_test",
    crate = ":libabr",
    rustc_flags = ANDROID_RUST_LINTS,
    deps = ["@zerocopy"],
)

rust_static_library(
    name = "libabr_c",
    srcs = [
        "src/c_staticlib.rs",
        "src/utils.rs",
    ],
    crate_name = "abr_c",
    crate_root = "src/c_staticlib.rs",
    edition = "2021",
    rustc_flags = ANDROID_RUST_LINTS,
    deps = [":libabr"],
)

rust_test(
    name = "libabr_c_test",
    crate = ":libabr_c",
    rustc_flags = ANDROID_RUST_LINTS,
)

test_suite(
    name = "libabr_tests",
    tests = [
        ":libabr_c_test",
        ":libabr_test",
    ],
)
