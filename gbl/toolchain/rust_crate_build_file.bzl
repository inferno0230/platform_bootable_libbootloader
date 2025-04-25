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

"""Generates BUILD file content for a rust crate."""

load("@bazel_tools//tools/build_defs/repo:local.bzl", "new_local_repository")

def rust_crate_build_file(
        name,
        rule = "rust_library",
        crate_name = "",
        deps = [],
        proc_macro_deps = [],
        features = [],
        edition = "2021",
        rustc_flags = []):
    """Generate BUILD file content for a rust crate

    This helper is suitable for crates that have straightforward build rules. Specifically, the
    crate contains a single Rust target that includes all source files under the repo.
    There is not any need of preprocessing, patching or source generation.

    Args:
        name (String): name of the rust_library target.
        rule (String): Bazel Rust rule to build, defaults to `rust_library`.
        crate_name (String): name of the rust_library crate, same as name by default.
        deps (List of strings): The `deps` field.
        proc_macro_deps (List of strings): The `proc_macro_deps` field.
        features (List of strings): The `features` field.
        edition (String): Rust edition.
        rustc_flags (List of strings): The `rustc_flags` field.

    Returns:
        A string for the BUILD file content.
    """
    crate_name = name if len(crate_name) == 0 else crate_name
    deps = "[{}]".format(",".join(["\"{}\"".format(ele) for ele in deps]))
    proc_macro_deps = "[{}]".format(",".join(["\"{}\"".format(ele) for ele in proc_macro_deps]))
    features = "[{}]".format(",".join(["\"{}\"".format(ele) for ele in features]))
    rustc_flags = "[{}]".format(",".join(["\"{}\"".format(ele) for ele in rustc_flags]))
    return """
load("@rules_rust//rust:defs.bzl", \"{rule}\")

{rule}(
    name = \"{}\",
    crate_name = \"{}\",
    srcs = glob(["**/*.rs"]),
    crate_features = {},
    edition = \"{edition}\",
    rustc_flags = {},
    visibility = ["//visibility:public"],
    deps = {},
    proc_macro_deps = {}
)
""".format(name, crate_name, features, rustc_flags, deps, proc_macro_deps, edition = edition, rule = rule)

def _rust_crate_build_file_ext_impl(ctx):
    for mod in ctx.modules:
        for repository_attrs in mod.tags.new_local_repository:
            new_local_repository(
                name = repository_attrs.name,
                path = repository_attrs.path,
                build_file_content = rust_crate_build_file(
                    name = repository_attrs.name,
                    rule = repository_attrs.rule,
                    crate_name = repository_attrs.crate_name,
                    deps = repository_attrs.deps,
                    proc_macro_deps = repository_attrs.proc_macro_deps,
                    features = repository_attrs.features,
                    edition = repository_attrs.edition,
                    rustc_flags = repository_attrs.rustc_flags,
                ),
            )

_new_local_repository = tag_class(attrs = {
    "name": attr.string(mandatory = True),
    "path": attr.string(mandatory = True),
    "rule": attr.string(default = "rust_library"),
    "crate_name": attr.string(),
    "deps": attr.string_list(),
    "proc_macro_deps": attr.string_list(),
    "features": attr.string_list(),
    "edition": attr.string(default = "2021"),
    "rustc_flags": attr.string_list(),
})
rust_crate_build_file_ext = module_extension(
    implementation = _rust_crate_build_file_ext_impl,
    tag_classes = {"new_local_repository": _new_local_repository},
)
