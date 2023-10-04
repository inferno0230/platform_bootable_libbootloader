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

"""
This file contains rules and logic to initialize GBL workspace.
"""

def _gbl_llvm_prebuilts_impl(repo_ctx):
    """Implementation for gbl_llvm_prebuilts

    The repository rule sets up a repo for hosting LLVM distribution. It can be provided manually
    via the `GBL_LLVM_PREBUILTS` environment variable. If it doesn't exist, the rule fetches from
    Android upstream.
    """
    prebuilts = repo_ctx.os.environ.get("GBL_LLVM_PREBUILTS")
    if prebuilts:
        repo_ctx.symlink(prebuilts, "llvm")
    else:
        repo_ctx.download_and_extract(
            url = "https://android.googlesource.com/platform/prebuilts/clang/host/linux-x86/+archive/86f4240c564c08c7d9b93c0bf8dfe18ddfbd5721/clang-r498229b.tar.gz",
            output = "llvm",
        )

    # The following files are needed for defining bindgen toolchain, we symlink them out to the
    # top level directory in case the the distribution repo has its own BUILD file which blocks
    # direct access.
    repo_ctx.symlink("llvm/lib/libc++.so", "libc++.so")
    repo_ctx.symlink("llvm/lib/libclang.so", "libclang.so")
    repo_ctx.symlink("llvm/bin/clang", "clang")

    # Get the bin directory so that we can access other LLVM tools by path.
    gbl_llvm_bin_dir = repo_ctx.execute(["readlink", "-f", "llvm/bin"]).stdout.strip("\n")

    # Get the builtin include directory, which is required by cc_toolchain config.
    clang = repo_ctx.execute(["readlink", "-f", "clang"]).stdout.strip("\n")
    llvm_resource_dir = repo_ctx.execute([clang, "--print-resource-dir"]).stdout.strip("\n")
    cpp_include = repo_ctx.execute(["readlink", "-f", "llvm/include/c++/v1"]).stdout.strip("\n")    
    builtin_includes = [
        #"{}".format(cpp_include),
        "{}/include".format(llvm_resource_dir),        
    ]

    # For the host toolchain, set up linux sysroot.
    linux_sysroot = repo_ctx.os.environ.get("GBL_LINUX_SYSROOT")
    if linux_sysroot:
        repo_ctx.symlink(prebuilts, "linux_sysroot")
    else:
        repo_ctx.download_and_extract(
            url = "https://android.googlesource.com/platform/prebuilts/gcc/linux-x86/host/x86_64-linux-glibc2.17-4.8/+archive/refs/heads/main/sysroot.tar.gz",
            output = "linux_sysroot",
        )
    
    repo_ctx.symlink("sysroot/usr/lib", "lib")
    builtin_includes +=\
        [
            #repo_ctx.execute(["readlink", "-f", "linux_sysroot/usr/include"]).stdout.strip("\n"),
            #repo_ctx.execute(["readlink", "-f", "linux_sysroot/usr/include/x86_64-linux-gnu"]).stdout.strip("\n")
        ]

    # Create a info.bzl file in the assembled repo to export the tool path and
    # builtin include directory.
    repo_ctx.file("info.bzl", """
def gbl_llvm_tool_path(tool_name):
    return "{}/" + tool_name

def gbl_llvm_builtin_include():
    return [{}]
""".format(gbl_llvm_bin_dir, ",".join(["\"{}\"".format(inc) for inc in builtin_includes])))

    # Add a BUILD file to make it a package
    repo_ctx.file("BUILD", """exports_files(glob(["**/*"]))""")

gbl_llvm_prebuilts = repository_rule(
    implementation = _gbl_llvm_prebuilts_impl,
    local = True,
    environ = ["GBL_LLVM_PREBUILTS", "GBL_LINUX_SYSROOT"],
)

def _gbl_custom_rust_sysroot(repo_ctx):
    """Implementation for gbl_custom_rust_sysroot

    The repository rule checks if a custom rust sysroot is provided via environmental variable
    `GBL_CUSTOM_RUST_SYSROOT`. If yes, it sets up a repo with a `rust_stdlib_filegroup` target to
    export the sysroot libraries. The rule is used when we need to export our own built sysroot
    libraries via //rust_sysroot:sysroot. See build_gbl.py for more detail.
    """
    sysroot_dir = repo_ctx.os.environ.get("GBL_CUSTOM_RUST_SYSROOT")
    if sysroot_dir:
        repo_ctx.symlink(sysroot_dir, "sysroot")

    # Always make a build file so that reference to the repository is always valid. When `sysroot`
    # does not exist, reference is a harmless noop (empty file group). This is the case when we are
    # building the sysroot itself.
    repo_ctx.file("BUILD", """
load("@rules_rust//rust:toolchain.bzl", "rust_stdlib_filegroup")

# Export all .rlib files found in this repo
rust_stdlib_filegroup(
    name = "stdlib",
    srcs = glob(
        ["**/*.rlib"],
        allow_empty = True,
    ),
    visibility = ["//visibility:public"],
)
""")

gbl_custom_rust_sysroot = repository_rule(
    implementation = _gbl_custom_rust_sysroot,
    local = True,
    environ = ["GBL_CUSTOM_RUST_SYSROOT"],
)
