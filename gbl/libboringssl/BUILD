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

load("@gbl//toolchain:gbl_workspace_util.bzl", "ANDROID_RUST_LINTS")
load("@gbl_llvm_prebuilts//:info.bzl", "LLVM_PREBUILTS_C_INCLUDE")
load("@rules_rust//rust:defs.bzl", "rust_library")
load("@rules_rust_bindgen//:defs.bzl", "rust_bindgen")

package(
    default_visibility = ["//visibility:public"],
)

exports_files(glob(["**/*"]))

rust_library(
    name = "sysdeps",
    srcs = glob(["sysdeps/src/**/*.rs"]),
    crate_name = "boringssl_sysdeps",
    edition = "2021",
    rustc_flags = ANDROID_RUST_LINTS,
    deps = [
        "@gbl//libc",
    ],
)

rust_library(
    name = "libboringssl",
    srcs = glob(["wrapper/src/**/*.rs"]),
    crate_name = "crypto",
    edition = "2021",
    rustc_flags = ANDROID_RUST_LINTS,
    deps = [
        ":crypto_bindgen",
        ":sysdeps",
        "@boringssl//:libcrypto_c_baremetal_static",
    ],
)

rust_library(
    name = "crypto_bindgen",
    srcs = [":libcrypto_bindgen_nostd"],
    rustc_flags = [
        "--allow=non_snake_case",
        "--allow=non_camel_case_types",
        "--allow=non_upper_case_globals",
    ],
)

rust_bindgen(
    name = "libcrypto_bindgen_nostd",
    bindgen_flags = [
        "--use-core",
        "--raw-line=#![no_std]",
        "--ctypes-prefix=core::ffi",
        "--allowlist-function=SHA512_Init",
        "--allowlist-function=SHA512_Update",
        "--allowlist-function=SHA512_Final",
        "--with-derive-default",
        "--allowlist-type=SHA512_CTX",
        "--allowlist-var=SHA512_DIGEST_LENGTH",
    ],
    cc_lib = "@boringssl//:libcrypto_c_baremetal",
    clang_flags = select({
        "//conditions:default": ["-m64"],
    }) + [
        "-I{}".format(LLVM_PREBUILTS_C_INCLUDE),
        "-nostdinc",
    ],
    header = "bindgen/crypto.h",
)
