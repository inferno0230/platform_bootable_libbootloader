// Copyright 2023-2024, The Android Open Source Project
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! A host utility tool to apply devicetree overlays.
//!
//! This functionality doesn't seem to be available anywhere on host machines, but can be useful
//! to analyze what a final DTB + DTBO would look like on a device.
//!
//! https://source.android.com/docs/core/architecture/dto/compile has one technique to manually
//! combine DTS files with `dtc` via `/include/`, but this doesn't work when the overlay DTS uses
//! `__overlay__`, so seems insufficient for many use cases.

use fdt::Fdt;
use std::{env, fs};

/// We may want to use a real argparse library in the future; for now it's easy enough to
/// only support one arg format: <program> <dtb> <dtbo> <output>.
const EXPECTED_ARGS: &str = "<program> <dtb_path> <dtbo_path> <out_path>";

/// Reads the entire contents of the file at `path` or panics if it can't be read.
fn read_file(path: &str) -> Vec<u8> {
    fs::read(path).unwrap_or_else(|e| panic!("Unable to read file at {}: {}", path, e))
}

/// Parses commandline args.
///
/// # Returns
/// (dtb_path, dtbo_path, output_path)
fn parse_args() -> [String; 3] {
    let mut args = env::args();
    args.next(); // program name
    let result = [args.next(), args.next(), args.next()]
        .map(|a| a.unwrap_or_else(|| panic!("Not enough arguments: {}", EXPECTED_ARGS)));
    if args.next().is_some() {
        panic!("Too many arguments: {}", EXPECTED_ARGS);
    }
    result
}

fn main() {
    let [dtb_path, dtbo_path, out_path] = parse_args();

    let mut dtb = read_file(&dtb_path);
    let dtbo = read_file(&dtbo_path);

    // Extend the buffer a bit to make room for the overlay.
    dtb.resize(dtb.len() + 2 * dtbo.len(), 0);

    // Create the `Fdt` and apply the overlay.
    let mut fdt = Fdt::new_mut(dtb)
        .unwrap_or_else(|e| panic!("{} does not appear to be a DTB: {}", dtb_path, e));
    if let Err(e) = fdt.multioverlay_apply(&[&dtbo]) {
        panic!("Failed to apply overlay at {}: {}", dtbo_path, e);
    }

    // Write the result out.
    match fs::write(&out_path, fdt) {
        Ok(()) => println!("Successfully wrote combined DTB to {}", out_path),
        Err(e) => panic!("Failed to write to {}: {}", out_path, e),
    };
}
