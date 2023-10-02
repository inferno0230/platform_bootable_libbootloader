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

def _gbl_llvm_toolchain_info_repo_impl(repo_ctx):
    """Implementation for gbl_llvm_toolchain_info_repo

    The repository rule gets the LLVM clang path from environment variable
    `GBL_LLVM_CLANG_PATH` and assembles a repo to export the value of LLVM
    tool path and builtin include directory, which are needed for toolchain
    definition.
    """

    # Get clang path from "GBL_LLVM_BIN_DIR" environment variable. Default to
    # host installed LLVM if it is not set.
    clang = repo_ctx.os.environ.get("GBL_LLVM_CLANG_PATH")
    if clang == None:
        fail("""

No LLVM clang provided in `GBL_LLVM_CLANG_PATH`.

Please set environment variable `GBL_LLVM_CLANG_PATH` to the path of the LLVM clang binary to use.

It is recommended to use the Android upstream LLVM prebuilt. For example, if you have a local Android source checkout, you can set it to:

    export GBL_LLVM_CLANG_PATH=<path to android source checkout>/prebuilts/clang/host/linux-x86/clang-r475365b/bin/clang

Note: The stable version number "clang-r475365b" might be different.

""")

    # Resolve absolute path if the given path is a symlink.
    clang = repo_ctx.execute(["readlink", "-f", clang]).stdout.strip("\n")

    # Get the directory. This assumes that the clang lives in a standard LLVM
    # distribution directory layout.
    gbl_llvm_bin_dir = repo_ctx.execute(["dirname", clang]).stdout.strip("\n")

    # Get the builtin include directory, which is required by cc_toolchain config.
    llvm_resource_dir = repo_ctx.execute([clang, "--print-resource-dir"]).stdout.strip("\n")
    builtin_include = "{}/include/".format(llvm_resource_dir)

    # Create a info.bzl file in the assembled repo to export the tool path and
    # builtin include directory.
    repo_ctx.file("info.bzl", """
def gbl_llvm_tool_path(tool_name):
    return "{}/" + tool_name

def gbl_llvm_builtin_include():
    return "{}"
""".format(gbl_llvm_bin_dir, builtin_include))

    # Export needed prebuilts files.
    llvm_root = repo_ctx.execute(["dirname", gbl_llvm_bin_dir]).stdout.strip("\n")
    repo_ctx.symlink(llvm_root, "llvm")

    # Add a BUILD file to make it a package
    repo_ctx.file("BUILD", """""")

gbl_llvm_toolchain_info_repo = repository_rule(
    implementation = _gbl_llvm_toolchain_info_repo_impl,
    local = True,
    environ = ["GBL_LLVM_CLANG_PATH"],
)


def _gbl_rust_custom_target_sysroot(repo_ctx):
    sysroot_dir = repo_ctx.os.environ.get("GBL_CUSTOM_RUST_SYSROOT")
    if sysroot_dir:
        repo_ctx.symlink(sysroot_dir, "sysroot")

    repo_ctx.file("BUILD", """
load("@rules_rust//rust:toolchain.bzl", "rust_stdlib_filegroup")

rust_stdlib_filegroup(
    name = "stdlib",
    srcs = glob(
        ["**/*.rlib"],
        allow_empty = True,
    ),
    visibility = ["//visibility:public"],
)

""")
    
gbl_rust_custom_target_sysroot = repository_rule(
    implementation = _gbl_rust_custom_target_sysroot,
    local = True,
    environ = ["GBL_CUSTOM_RUST_SYSROOT"],
)


def _gbl_bindgen_repo(repo_ctx):
    bindgen_path = repo_ctx.os.environ.get("GBL_RUST_BINDGEN_PATH")
    if not bindgen_path:
        fail("""
No bindgen provided in `GBL_RUST_BINDGEN_PATH`.

Please set environment variable `GBL_RUST_BINDGEN_PATH` to the path of the bindgen to use.
""")
    repo_ctx.symlink(bindgen_path, "bindgen")

    # Create an executable target rule that generates a symlink to the provided bindgen.
    # This is needed because "rust_bindgen_toolchain" cannot take path directly but a label to
    # an executable Bazel build target.
    repo_ctx.file("bindgen_prebuilt_binary.bzl", """
def _bindgen_prebuilt_binary_impl(ctx):
    out = ctx.actions.declare_symlink(ctx.label.name)
    ctx.actions.symlink(
        output = out,
        target_path = "{}",
    )
    return [DefaultInfo(files = depset([out]), executable = out)]

bindgen_prebuilt_binary = rule(
    implementation = _bindgen_prebuilt_binary_impl,
    executable = True,
)

""".format(bindgen_path))

    # BUILD file
    repo_ctx.file("BUILD", """
load("bindgen_prebuilt_binary.bzl", "bindgen_prebuilt_binary")
exports_files(["bindgen"])

bindgen_prebuilt_binary(
    name = "bindgen_prebuilt",
    visibility = ["//visibility:public"],
)
""")


    
gbl_bindgen_repo = repository_rule(
    implementation = _gbl_bindgen_repo,
    local = True,
    environ = ["GBL_RUST_BINDGEN_PATH"],
)


