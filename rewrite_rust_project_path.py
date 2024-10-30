import json
import os
import logging
import tempfile


# To generate rust-project.json from bazel, run
# bazel run @rules_rust//tools/rust_analyzer:gen_rust_project --norepository_disable_download @gbl//efi:main
# However, this yields incorrect souce path.
# Your source file
# /usr/local/google/home/zhangkelvin/uefi-gbl-mainline/bootable/libbootloader/gbl/efi/src/main.rs
# would turn into
# /usr/local/google/home/uefi-gbl-mainline/out/bazel/output_user_root/e14d642d361d598c63507c64a56ecbc7/execroot/_main/external/gbl/efi/src/main.rs
# and this confuses the rust-analyzer. This script will resolve the right
# source path for you by checking if any of the parent path is a symlink,
# and resolve all symlinks to final destination.


# If a path has a prefix which is a symlink, resolve that
# symlink to final destination.
def resolve_path(path: str, root_path: str, cache: dict):
  if not os.path.exists(path):
    return path
  for (key, val) in cache.items():
    if path.startswith(key):
      return val + path.removeprefix(key)
  dirname = path
  if os.path.isfile(dirname):
    dirname = os.path.dirname(dirname)
  while dirname != "/" and dirname != root_path:
    new_dir = dirname
    while os.path.islink(new_dir):
      new_dir = os.readlink(new_dir)
    if new_dir != dirname:
      cache[dirname] = new_dir
      logging.info("Re-writing %s to %s", dirname, new_dir)
      return new_dir + path.removeprefix(dirname)
    dirname = os.path.dirname(dirname)
  return path


def traverse(obj: dict, root_path: str, cache: dict):
  if isinstance(obj, dict):
    for (key, val) in obj.items():
      if key == "root_module" or key == "CARGO_MANIFEST_DIR":
        obj[key] = resolve_path(val, root_path, cache)
        continue
      traverse(val, root_path, cache)
  elif isinstance(obj, list):
    for item in obj:
      traverse(item, root_path, cache)


def main(argv):
  logging.basicConfig(level=logging.INFO)
  rust_project_json_path = "rust-project.json"
  if len(argv) == 2:
    rust_project_json_path = argv[1]
  rust_project_json_path = os.path.realpath(rust_project_json_path)
  project_root_path = os.path.dirname(rust_project_json_path)
  logging.info("Using %s as project root path", project_root_path)
  with open(rust_project_json_path, "r") as fp:
    data = json.load(fp)
    traverse(data, project_root_path, {})

  with tempfile.NamedTemporaryFile("w+") as fp:
    json.dump(data, fp.file, indent=True)
    os.rename(fp.name, rust_project_json_path)
    # create the tempfile again so deleting it works after exiting this scope
    with open(fp.name, "w"):
      pass


if __name__ == '__main__':
  import sys
  main(sys.argv)
