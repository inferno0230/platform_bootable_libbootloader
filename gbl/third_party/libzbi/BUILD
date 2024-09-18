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

load("@gbl_llvm_prebuilts//:info.bzl", "LLVM_PREBUILTS_C_INCLUDE")
load("@rules_rust//bindgen:defs.bzl", "rust_bindgen")
load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")

rust_library(
    name = "libzbi",
    srcs = glob(["**/*.rs"]) + ["src/defs.rs"],
    crate_name = "zbi",
    data = [":zbi_format_defs_genrule"],
    edition = "2021",
    visibility = ["//visibility:public"],
    deps = [
        "@bitflags",
        "@zerocopy",
    ],
)

rust_test(
    name = "libzbi_test",
    crate = ":libzbi",
    deps = [
        "@bitflags",
        "@hex",
        "@zerocopy",
    ],
)

# Newer version of `rust_bindgen` requires a `cc_library` target that actually produces a static
# library and instead of only headers. Thus we generate a placeholder source file to meet the
# requirement.
genrule(
    name = "bindgen_noop_cc",
    outs = ["bindgen_noop_cc.cc"],
    cmd = "touch $(OUTS)",
)

# TODO(https://github.com/rust-lang/rust-bindgen/issues/316): Remove this sed
# invocation when bindgen supports macros containing type casts.
# sed#1: join lines split with '\'
# sed#2: replace matching defines with static const of specified type.
genrule(
    name = "zbi_format_gen",
    srcs = [
        "@zbi_format//:include/lib/zbi-format/board.h",
        "@zbi_format//:include/lib/zbi-format/cpu.h",
        "@zbi_format//:include/lib/zbi-format/driver-config.h",
        "@zbi_format//:include/lib/zbi-format/graphics.h",
        "@zbi_format//:include/lib/zbi-format/kernel.h",
        "@zbi_format//:include/lib/zbi-format/memory.h",
        "@zbi_format//:include/lib/zbi-format/partition.h",
        "@zbi_format//:include/lib/zbi-format/reboot.h",
        "@zbi_format//:include/lib/zbi-format/zbi.h",
    ],
    outs = ["zbi-format.h"],
    cmd = """
for f in $(SRCS); do
  cat "$${f}" \
    | sed -e ':x /\\\\$$/ { N; s/\\\\\\n//g ; bx }' \
    | sed -E 's/#define (\\w+) +\\(\\((\\w+)\\)\\((.+)\\)\\).*/static const \\2 \\1 = (\\3);/g' \
    >> "$(OUTS)"
done
""",
)

cc_library(
    name = "zbi_format_c_headers",
    srcs = [":bindgen_noop_cc"],
    hdrs = ["zbi-format.h"],
    includes = ["."],
    deps = ["zbi_format_gen"],
)

rust_bindgen(
    name = "zbi_format_defs_bindgen",
    bindgen_flags = [
        "--ctypes-prefix",
        "core::ffi",
        "--use-core",
        "--with-derive-partialeq",
        "--with-derive-default",
        "--with-derive-custom-struct=zbi_.*_t=AsBytes,FromBytes,FromZeroes,KnownLayout",
        "--allowlist-type=zbi_.+_t",
        "--allowlist-var=ZBI_.+",
        "--blocklist-type=zbi_topology_.+_t_.*",
        "--blocklist-type=zbi_topology_(entity|architecture_info|processor|node)_t",
        "--raw-line",
        """
#![allow(non_camel_case_types)]
#![allow(non_snake_case)]
#![allow(missing_docs)]
// Allow non-conventional naming for imports from C/C++.
#![allow(clippy::undocumented_unsafe_blocks)]
// Allow unused definitions
#![allow(dead_code, unused_results)]

use zerocopy::{AsBytes, FromBytes, FromZeroes, KnownLayout};""",
    ],
    cc_lib = ":zbi_format_c_headers",
    # For x86_32, we need to explicitly specify 32bit architecture.
    clang_flags = select(
        {
            "@gbl//toolchain:gbl_rust_uefi_x86_32": ["-m32"],
            "//conditions:default": ["-m64"],
        },
    ) + [
        "-I{}".format(LLVM_PREBUILTS_C_INCLUDE),
        "-nostdinc",
    ],
    header = "zbi-format.h",
)

# Copy the generated source to "src/defs.rs" in the output assembly, so that zbi-rs can include it
# as a source.
genrule(
    name = "zbi_format_defs_genrule",
    srcs = [":zbi_format_defs_bindgen"],
    outs = ["src/defs.rs"],
    cmd = "cat $(location :zbi_format_defs_bindgen) > $@",
)
