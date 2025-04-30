# Copyright (C) 2025 The Android Open Source Project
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

load("@rules_cc//cc:defs.bzl", "cc_library")
load("@rules_rust//rust:defs.bzl", "rust_library")
load("//toolchain:gbl_toolchain.bzl", "link_static_cc_library")
load("//toolchain:gbl_workspace_util.bzl", "ANDROID_RUST_LINTS")

exports_files(glob(["**/*"]))

rust_library(
    name = "sysdeps",
    srcs = glob(["**/*.rs"]),
    crate_name = "boringssl_sysdeps",
    edition = "2021",
    rustc_flags = ANDROID_RUST_LINTS,
    deps = [
        "@gbl//libc",
    ],
)

cc_library(
    name = "libcrypto_c_baremetal",
    srcs = ["@boringssl//:crypto_sources"],
    hdrs = [
        "@boringssl//:bcm_internal_headers",
        "@boringssl//:crypto_headers",
        "@boringssl//:crypto_internal_headers",
    ],
    copts = [
        "-Werror",
        "-Wno-unused-parameter",
        "-Wno-error=format",
        "-Xclang -target-feature",
        "-Xclang -sve",
        "-fvisibility=hidden",
        "-fno-lto",
        "-DOPENSSL_SMALL",
        "-DOPENSSL_NO_ASM",
        "-DANDROID_BAREMETAL",
        "-DBORINGSSL_IMPLEMENTATION",
        "-DBORINGSSL_SHARED_LIBRARY",
        "-DBORINGSSL_NO_STATIC_INITIALIZER",
    ],
    cxxopts = [
        "-Wall",
        "-Werror",
        "-std=c++17",
    ],
    includes = [
        "include",
        "src/include",
    ],
    visibility = ["//visibility:public"],
    deps = [
        "@gbl//libc:headers",
    ],
)

link_static_cc_library(
    name = "libcrypto_c_baremetal_static",
    cc_library = ":libcrypto_c_baremetal",
    visibility = ["//visibility:public"],
)
