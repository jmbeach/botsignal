// Tests for cla-ko97: Cargo.toml has platform-conditional dependencies
//
// These tests will FAIL until:
//   - alerter_rs, objc2, objc2-foundation, objc2-app-kit, accessibility-sys,
//     core-foundation are moved under
//     [target.'cfg(target_os = "macos")'.dependencies]
//   - notify-rust is added under
//     [target.'cfg(target_os = "linux")'.dependencies]
//
// The tests read and parse Cargo.toml directly so they fail at runtime rather
// than at compile time (the compiler cannot gate this check).

use std::fs;
use std::path::Path;

/// Load and parse Cargo.toml from the workspace root.
fn load_cargo_toml() -> toml::Value {
    // Integration tests run from the crate root, so Cargo.toml is one level up
    // from the test binary's working directory. Use the CARGO_MANIFEST_DIR env
    // var which Cargo sets to the crate root during `cargo test`.
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let cargo_toml_path = Path::new(manifest_dir).join("Cargo.toml");
    let contents = fs::read_to_string(&cargo_toml_path)
        .unwrap_or_else(|e| panic!("Failed to read Cargo.toml at {:?}: {}", cargo_toml_path, e));
    contents
        .parse::<toml::Value>()
        .expect("Cargo.toml must be valid TOML")
}

/// Extract dependency names from a TOML table (handles both `dep = "version"`
/// and `dep = { version = "...", features = [...] }` forms).
fn dep_names_in_table(table: &toml::Value) -> Vec<String> {
    match table.as_table() {
        Some(t) => t.keys().cloned().collect(),
        None => vec![],
    }
}

// ---------------------------------------------------------------------------
// alerter_rs must NOT appear under [dependencies] (must be macOS-conditional).
// ---------------------------------------------------------------------------

// @spec PLAT-008
#[test]
fn alerter_rs_is_not_in_unconditional_dependencies() {
    let cargo = load_cargo_toml();
    let deps = cargo.get("dependencies").cloned().unwrap_or(toml::Value::Table(Default::default()));
    let names = dep_names_in_table(&deps);
    assert!(
        !names.contains(&"alerter_rs".to_string()),
        "alerter_rs must NOT be in [dependencies] — it must be gated under \
        [target.'cfg(target_os = \"macos\")'.dependencies]. \
        Found it in unconditional [dependencies]."
    );
}

// ---------------------------------------------------------------------------
// objc2 must NOT appear under [dependencies].
// ---------------------------------------------------------------------------

// @spec PLAT-008
#[test]
fn objc2_is_not_in_unconditional_dependencies() {
    let cargo = load_cargo_toml();
    let deps = cargo.get("dependencies").cloned().unwrap_or(toml::Value::Table(Default::default()));
    let names = dep_names_in_table(&deps);
    assert!(
        !names.contains(&"objc2".to_string()),
        "objc2 must NOT be in [dependencies] — it must be gated under \
        [target.'cfg(target_os = \"macos\")'.dependencies]."
    );
}

// ---------------------------------------------------------------------------
// objc2-foundation must NOT appear under [dependencies].
// ---------------------------------------------------------------------------

// @spec PLAT-008
#[test]
fn objc2_foundation_is_not_in_unconditional_dependencies() {
    let cargo = load_cargo_toml();
    let deps = cargo.get("dependencies").cloned().unwrap_or(toml::Value::Table(Default::default()));
    let names = dep_names_in_table(&deps);
    assert!(
        !names.contains(&"objc2-foundation".to_string()),
        "objc2-foundation must NOT be in [dependencies] — it must be gated under \
        [target.'cfg(target_os = \"macos\")'.dependencies]."
    );
}

// ---------------------------------------------------------------------------
// objc2-app-kit must NOT appear under [dependencies].
// ---------------------------------------------------------------------------

// @spec PLAT-008
#[test]
fn objc2_app_kit_is_not_in_unconditional_dependencies() {
    let cargo = load_cargo_toml();
    let deps = cargo.get("dependencies").cloned().unwrap_or(toml::Value::Table(Default::default()));
    let names = dep_names_in_table(&deps);
    assert!(
        !names.contains(&"objc2-app-kit".to_string()),
        "objc2-app-kit must NOT be in [dependencies] — it must be gated under \
        [target.'cfg(target_os = \"macos\")'.dependencies]."
    );
}

// ---------------------------------------------------------------------------
// accessibility-sys must NOT appear under [dependencies].
// ---------------------------------------------------------------------------

// @spec PLAT-008
#[test]
fn accessibility_sys_is_not_in_unconditional_dependencies() {
    let cargo = load_cargo_toml();
    let deps = cargo.get("dependencies").cloned().unwrap_or(toml::Value::Table(Default::default()));
    let names = dep_names_in_table(&deps);
    assert!(
        !names.contains(&"accessibility-sys".to_string()),
        "accessibility-sys must NOT be in [dependencies] — it must be gated under \
        [target.'cfg(target_os = \"macos\")'.dependencies]."
    );
}

// ---------------------------------------------------------------------------
// core-foundation must NOT appear under [dependencies].
// ---------------------------------------------------------------------------

// @spec PLAT-008
#[test]
fn core_foundation_is_not_in_unconditional_dependencies() {
    let cargo = load_cargo_toml();
    let deps = cargo.get("dependencies").cloned().unwrap_or(toml::Value::Table(Default::default()));
    let names = dep_names_in_table(&deps);
    assert!(
        !names.contains(&"core-foundation".to_string()),
        "core-foundation must NOT be in [dependencies] — it must be gated under \
        [target.'cfg(target_os = \"macos\")'.dependencies]."
    );
}

// ---------------------------------------------------------------------------
// Helpers for reading target-conditional dependency tables.
// ---------------------------------------------------------------------------

/// Navigate to target.'cfg(target_os = "macos")'.dependencies and return the
/// dependency names found there, or an empty vec if the table doesn't exist.
fn macos_dep_names(cargo: &toml::Value) -> Vec<String> {
    cargo
        .get("target")
        .and_then(|t| t.get(r#"cfg(target_os = "macos")"#))
        .and_then(|t| t.get("dependencies"))
        .map(dep_names_in_table)
        .unwrap_or_default()
}

/// Navigate to target.'cfg(target_os = "linux")'.dependencies and return the
/// dependency names found there, or an empty vec if the table doesn't exist.
fn linux_dep_names(cargo: &toml::Value) -> Vec<String> {
    cargo
        .get("target")
        .and_then(|t| t.get(r#"cfg(target_os = "linux")"#))
        .and_then(|t| t.get("dependencies"))
        .map(dep_names_in_table)
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// alerter_rs must appear under the macOS-conditional target table.
// ---------------------------------------------------------------------------

// @spec PLAT-008
#[test]
fn alerter_rs_is_in_macos_conditional_dependencies() {
    let cargo = load_cargo_toml();
    let names = macos_dep_names(&cargo);
    assert!(
        names.contains(&"alerter_rs".to_string()),
        "alerter_rs must be present in \
        [target.'cfg(target_os = \"macos\")'.dependencies], \
        but it was not found there. Found: {:?}",
        names
    );
}

// ---------------------------------------------------------------------------
// objc2 must appear under the macOS-conditional target table.
// ---------------------------------------------------------------------------

// @spec PLAT-008
#[test]
fn objc2_is_in_macos_conditional_dependencies() {
    let cargo = load_cargo_toml();
    let names = macos_dep_names(&cargo);
    assert!(
        names.contains(&"objc2".to_string()),
        "objc2 must be present in \
        [target.'cfg(target_os = \"macos\")'.dependencies], \
        but it was not found there. Found: {:?}",
        names
    );
}

// ---------------------------------------------------------------------------
// objc2-foundation must appear under the macOS-conditional target table.
// ---------------------------------------------------------------------------

// @spec PLAT-008
#[test]
fn objc2_foundation_is_in_macos_conditional_dependencies() {
    let cargo = load_cargo_toml();
    let names = macos_dep_names(&cargo);
    assert!(
        names.contains(&"objc2-foundation".to_string()),
        "objc2-foundation must be present in \
        [target.'cfg(target_os = \"macos\")'.dependencies], \
        but it was not found there. Found: {:?}",
        names
    );
}

// ---------------------------------------------------------------------------
// objc2-app-kit must appear under the macOS-conditional target table.
// ---------------------------------------------------------------------------

// @spec PLAT-008
#[test]
fn objc2_app_kit_is_in_macos_conditional_dependencies() {
    let cargo = load_cargo_toml();
    let names = macos_dep_names(&cargo);
    assert!(
        names.contains(&"objc2-app-kit".to_string()),
        "objc2-app-kit must be present in \
        [target.'cfg(target_os = \"macos\")'.dependencies], \
        but it was not found there. Found: {:?}",
        names
    );
}

// ---------------------------------------------------------------------------
// accessibility-sys must appear under the macOS-conditional target table.
// ---------------------------------------------------------------------------

// @spec PLAT-008
#[test]
fn accessibility_sys_is_in_macos_conditional_dependencies() {
    let cargo = load_cargo_toml();
    let names = macos_dep_names(&cargo);
    assert!(
        names.contains(&"accessibility-sys".to_string()),
        "accessibility-sys must be present in \
        [target.'cfg(target_os = \"macos\")'.dependencies], \
        but it was not found there. Found: {:?}",
        names
    );
}

// ---------------------------------------------------------------------------
// core-foundation must appear under the macOS-conditional target table.
// ---------------------------------------------------------------------------

// @spec PLAT-008
#[test]
fn core_foundation_is_in_macos_conditional_dependencies() {
    let cargo = load_cargo_toml();
    let names = macos_dep_names(&cargo);
    assert!(
        names.contains(&"core-foundation".to_string()),
        "core-foundation must be present in \
        [target.'cfg(target_os = \"macos\")'.dependencies], \
        but it was not found there. Found: {:?}",
        names
    );
}

// ---------------------------------------------------------------------------
// notify-rust must appear under the Linux-conditional target table.
// ---------------------------------------------------------------------------

// @spec PLAT-008
#[test]
fn notify_rust_is_in_linux_conditional_dependencies() {
    let cargo = load_cargo_toml();
    let names = linux_dep_names(&cargo);
    assert!(
        names.contains(&"notify-rust".to_string()),
        "notify-rust must be present in \
        [target.'cfg(target_os = \"linux\")'.dependencies], \
        but it was not found there. Found: {:?}",
        names
    );
}

// ---------------------------------------------------------------------------
// notify-rust must NOT be in unconditional [dependencies].
// ---------------------------------------------------------------------------

// @spec PLAT-008
#[test]
fn notify_rust_is_not_in_unconditional_dependencies() {
    let cargo = load_cargo_toml();
    let deps = cargo.get("dependencies").cloned().unwrap_or(toml::Value::Table(Default::default()));
    let names = dep_names_in_table(&deps);
    assert!(
        !names.contains(&"notify-rust".to_string()),
        "notify-rust must NOT be in unconditional [dependencies] — it must be gated under \
        [target.'cfg(target_os = \"linux\")'.dependencies]."
    );
}
