# Copyright (C) 2023-2024 The Android Open Source Project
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
load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")

package(
    default_visibility = ["//visibility:public"],
)

# Compile mkbootimg rust API along with libbootimg
genrule(
    name = "bootimg_src",
    srcs = ["@mkbootimg//:rust/bootimg.rs"],
    outs = ["src/bootimg.rs"],
    cmd = "cp $(SRCS) $(OUTS)",
)

rust_library(
    name = "bootimg_private",
    srcs = ["@mkbootimg//:rust/bootimg_priv.rs"],
    # Enable no_std in bootimg_priv.rs
    crate_features = ["no_std"],
    rustc_flags = [
        "-A",
        "dead-code",
        "-A",
        "non-camel-case-types",
    ],
    deps = ["@zerocopy"],
)

rust_library(
    name = "libbootimg",
    srcs = [
        "src/lib.rs",
        ":bootimg_src",
    ],
    crate_name = "bootimg",
    rustc_flags = ANDROID_RUST_LINTS,
    deps = [
        ":bootimg_private",
        "@gbl//liberror",
        "@zerocopy",
    ],
)

rust_test(
    name = "libbootimg_test",
    crate = ":libbootimg",
    rustc_flags = ANDROID_RUST_LINTS,
)
