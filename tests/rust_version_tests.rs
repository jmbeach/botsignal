// Local builds take their Rust version from rust-toolchain.toml. CI installs the
// one in .github/workflows/ci.yml, but cargo still follows rust-toolchain.toml
// there, so bumping only one file would leave CI on a version ci.yml doesn't name.

use std::fs;
use std::path::Path;

fn read(name: &str) -> String {
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(name))
        .unwrap_or_else(|error| panic!("could not read {name}: {error}"))
}

#[test]
fn ci_and_local_builds_use_the_same_rust_version() {
    let toolchain: toml::Value = read("rust-toolchain.toml").parse().unwrap();
    let local = toolchain["toolchain"]["channel"].as_str().unwrap();

    let workflow = read(".github/workflows/ci.yml");
    let ci: Vec<&str> = workflow
        .lines()
        .filter_map(|line| line.trim().strip_prefix("RUST_VERSION:"))
        .map(str::trim)
        .collect();

    assert_eq!(
        ci,
        [local],
        "RUST_VERSION in ci.yml must match rust-toolchain.toml"
    );
}
