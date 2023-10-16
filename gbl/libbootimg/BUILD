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

load("@rules_rust//bindgen:bindgen.bzl", "rust_bindgen")
load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")

package(
    default_visibility = ["//visibility:public"],
)

# The upstream sources have not migrated to "no_std" and thus can't be used in the EFI toolchain.
# For now, the workaround is to copy over and assembled them into a top level crate that enforces
# no_std.
genrule(
    name = "bootimg_sources_gen",
    srcs = [
        "@mkbootimg//:rust/bootimg.rs",
        "@mkbootimg//:rust/bootimg_priv.rs",
    ],
    outs = [
        "src/bootimg.rs",
        "src/bootimg_priv.rs",
    ],
    # Copy each src[i] to outs[i]
    cmd = """
        IFS=" " read -a srcs <<< "$(SRCS)" && \
        IFS=" " read -a outs <<< "$(OUTS)" && \
        for index in $${!srcs[@]}; do cp $${srcs[$$index]} $${outs[$$index]}; done
""",
)

rust_library(
    name = "bootimg_private",
    srcs = [
        "src/defs.rs",
        "src/bootimg_priv.rs",
    ],
    crate_root = "src/defs.rs",
    deps = [ "@zerocopy" ],
    data = [ ":bootimg_sources_gen" ],
)

rust_library(
    name = "libbootimg",
    srcs = [
        "src/bootimg.rs",
        "src/lib.rs",
    ],
    crate_name = "bootimg",
    data = [ ":bootimg_sources_gen" ],
    deps = [
        ":bootimg_private",
        "@zerocopy",
    ],
)

rust_test(
    name = "libbootimg_test",
    crate = ":libbootimg",
)
