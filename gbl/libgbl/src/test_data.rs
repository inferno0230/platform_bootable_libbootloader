// Copyright 2025, The Android Open Source Project
//! Test data resolution helper.

use std::path::{Path, PathBuf};

#[cfg(any(test, android_baremetal_host_test))]
pub fn get_test_data_path(path: &str) -> PathBuf {
    let candidates = [
        format!("gbl/libgbl/testdata/{}", path),
        format!("libgbl/testdata/{}", path),
        format!("external/gbl+/libgbl/testdata/{}", path),
        format!("../gbl+/libgbl/testdata/{}", path),
        format!("../_main/libgbl/testdata/{}", path),
    ];
    for c in &candidates {
        let p = PathBuf::from(c);
        if p.exists() {
            return p;
        }
    }
    let file_name = Path::new(path).file_name().unwrap().to_str().unwrap();
    if let Ok(out) =
        std::process::Command::new("find").arg("..").arg("-name").arg(file_name).output()
    {
        for p in String::from_utf8_lossy(&out.stdout).lines() {
            let pb = PathBuf::from(p);
            if pb.exists() {
                return pb;
            }
        }
    }
    panic!("Could not find test data file '{}'. CWD: {:?}", path, std::env::current_dir());
}
