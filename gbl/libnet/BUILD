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

load("@gbl_llvm_prebuilts//:info.bzl", "LLVM_PREBUILTS_C_INCLUDE")
load("@rules_rust//bindgen:bindgen.bzl", "rust_bindgen")
load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")

package(
    default_visibility = ["//visibility:public"],
)

cc_library(
    name = "net_defs_header",
    hdrs = ["defs/protocols.h"],
    includes = ["defs"],
)

rust_bindgen(
    name = "net_defs_bindgen",
    bindgen_flags = [
        "--ctypes-prefix",
        "core::ffi",
        "--use-core",
        "--no-layout-tests",
        "--with-derive-partialeq",
        "--with-derive-default",
        "--with-derive-custom-struct=.*=AsBytes,FromBytes,FromZeroes",
        "--allowlist-type",
        "(EthernetHeader|Ip.*|Icmp.*|Tcp.*|Udp.*|ETHERNET_PROTOCOL_TYPE.*|IP_PROTOCOL_TYPE.*|ICMP6_TYPE|TCP.*)",
        "--raw-line",
        """
#![allow(non_camel_case_types)]
#![allow(non_snake_case)]
#![cfg_attr(not(test), no_std)]

use zerocopy::{AsBytes, FromBytes, FromZeroes};""",
    ],
    cc_lib = ":net_defs_header",
    # For x86_32, we need to explicitly specify 32bit architecture.
    clang_flags = select({
        "@gbl//toolchain:gbl_rust_uefi_x86_32": ["-m32"],
        "//conditions:default": ["-m64"],
    }) + ["-I{}".format(LLVM_PREBUILTS_C_INCLUDE)],
    header = "defs/protocols.h",
)

rust_library(
    name = "net_defs",
    srcs = [":net_defs_bindgen"],
    edition = "2021",
    deps = ["@zerocopy"],
)

rust_library(
    name = "libnet",
    srcs = [
        "src/ethernet.rs",
        "src/frame.rs",
        "src/icmp6.rs",
        "src/ip6.rs",
        "src/lib.rs",
        "src/pool.rs",
        "src/socket.rs",
        "src/tcp.rs",
    ],
    crate_name = "net",
    edition = "2021",
    deps = [
        ":net_defs",
        "@gbl//libefi",
        "@zerocopy",
    ],
)

rust_test(
    name = "libnet_test",
    crate = ":libnet",
)
