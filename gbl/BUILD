load(":readme.bzl", "readme_check")

readme_check(
    name = "readme_check",
    readme = "README.md",
    # Note: can't read files in subpackages, not sure how to add a dependency on all,
    # globbed, subpackages and all the rust_lib targets they contain.
    deps = [
        "@gbl//efi:main",
        "@gbl//libavb:sysdeps",
        "@gbl//libboot",
        "@gbl//libbootconfig",
        "@gbl//libbootimg",
        "@gbl//libc",
        "@gbl//libefi",
        "@gbl//libfastboot",
        "@gbl//libfdt",
        "@gbl//libgbl",
        "@gbl//libmisc",
        "@gbl//libsafemath",
        "@gbl//libstorage",
    ],
)
