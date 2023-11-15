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

load("@gbl//toolchain:gbl_toolchain.bzl", "link_static_cc_library")

package(
    default_visibility = ["//visibility:public"],
)

exports_files(glob(["**/*"]))

cc_library(
    name = "headers",
    hdrs = [
        "include/lib/arch/arm64/system-asm.h",
        "include/lib/arch/asm.h",
        "include/lib/arch/cache.h",
        "include/lib/arch/internal/cache_loop.h",
    ],
    includes = ["include"],
)

cc_library(
    name = "cache",
    srcs = ["cache-ops.S"],
    defines = ["__ASSEMBLER__"],
    includes = ["."],
    deps = [
        ":headers",
        "@gbl//third_party/fuchsia/zircon/kernel/lib/arch:headers",
    ],
)

link_static_cc_library(
    name = "cache_staticlib",
    cc_library = ":cache",
)
