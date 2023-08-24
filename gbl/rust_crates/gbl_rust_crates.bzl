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

load("@rules_rust//crate_universe:defs.bzl", "crates_repository")

def _gbl_fetch_remote_rust_crate_impl(repo_ctx):
    """Implementation for _gbl_fetch_remote_rust_crate

    The rule downloads the crate archive from the given url and sets up
    necessary BUILD, Cargo.lock file.
    """

    repo_ctx.download_and_extract(
        output = ".",
        url = repo_ctx.attr.urls,
    )

    repo_ctx.file("BUILD", """
load("@{}//:defs.bzl", "aliases", "all_crate_deps")
load("@rules_rust//rust:defs.bzl", "rust_library")

package(
    default_visibility = ["//visibility:public"],
)

rust_library(
    name = "{}",
    srcs = glob(["**/*.rs"]),
    aliases = aliases(),
    edition = "2021",
    proc_macro_deps = all_crate_deps(proc_macro = True),
    deps = all_crate_deps(normal = True),
)

""".format(repo_ctx.attr.crate_index, repo_ctx.attr.name))

    cargo_lock_file = repo_ctx.path("Cargo.lock")
    if not cargo_lock_file.exists:
        repo_ctx.file("Cargo.lock", "")
    


_gbl_fetch_remote_rust_crate = repository_rule(
    implementation = _gbl_fetch_remote_rust_crate_impl,
    local = True,
    attrs = {
        "urls": attr.string_list(),
        "crate_index": attr.string(),
    },
)


def gbl_remote_rust_crate(
    name,
    urls,
):
    """Download a Rust crate from a remote source and generate bazel dependencies.

    Args:
        name (String): Name of the target.
        urls: (String/List of String): (List of) url(s) to the crate archive.
    """
    crate_index = "{}_crate_index".format(name)

    _gbl_fetch_remote_rust_crate(
        name = name,
        urls = urls,
        crate_index = crate_index,
    )

    crates_repository(
        name = crate_index,
        cargo_lockfile = "@{}//:Cargo.lock".format(name),
        generator = "@cargo_bazel_bootstrap//:cargo-bazel",
        manifests = ["@{}//:Cargo.toml".format(name)],
        #rust_toolchain_rustc_template = "@rust_uefi_x86_64__x86_64-unknown-uefi__stable_tools//:bin/rustc"
        supported_platform_triples = [
            "x86_64-unknown-uefi",
            "i686-unknown-uefi",
            "aarch64-unknown-uefi",
            "riscv64gc-unknown-linux-gnu",
        ]
    )

