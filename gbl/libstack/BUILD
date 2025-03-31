load("@gbl//toolchain:gbl_toolchain.bzl", "link_static_cc_library")
load("@rules_cc//cc:defs.bzl", "cc_library")
load("@gbl//toolchain:gbl_workspace_util.bzl", "ANDROID_RUST_LINTS")
load("@rules_rust//rust:defs.bzl", "rust_library", "rust_test")

package(
    default_visibility = ["//visibility:public"],
)

cc_library(
    name="c_libstack",
    srcs = glob(
        ["src/*.c"],
    ),
    deps = [
        "@gbl//libefi_types:efi_c_headers",
    ],
)

link_static_cc_library(
    name = "c_libstack_staticlib",
    cc_library = ":c_libstack",
)

rust_library(
    name = "libstack",
    srcs = glob(
        ["**/*.rs"],
    ),
    edition = "2021",
    deps = [
        ":c_libstack_staticlib",
        "@gbl//libefi_types",
    ],
    rustc_flags = ANDROID_RUST_LINTS,
    visibility = ["//visibility:public"],
)

rust_test(
    name = "libstack_test",
    crate = ":libstack",
    rustc_flags = ANDROID_RUST_LINTS,
)
