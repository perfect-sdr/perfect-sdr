// SPDX-License-Identifier: MPL-2.0

//! Tells the station the version of the app it belongs to.

fn main() {
    println!("cargo:rerun-if-changed=../../Cargo.toml");
    let workspace = std::fs::read_to_string("../../Cargo.toml").expect("the workspace is there");
    let line = workspace.lines().find_map(|l| l.strip_prefix("version = "));
    let version = line.expect("the workspace has a version").trim_matches('"');
    println!("cargo:rustc-env=PERFECT_SDR_VERSION={version}");
}
