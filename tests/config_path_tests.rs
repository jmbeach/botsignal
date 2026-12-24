//! Runs the real binary with a temporary home directory and checks where the settings file lands.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Run `keygen` with `home` as the home directory and return the key it prints.
/// `XDG_CONFIG_HOME` points outside `~/.config`, so that on Linux the platform config
/// directory differs from the expected location, as it always does on macOS.
fn keygen(home: &Path) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_botsignal"))
        .arg("keygen")
        .current_dir(home)
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("xdg"))
        .env_remove("BOTSIGNAL_CONFIG")
        .output()
        .expect("failed to run keygen");
    assert!(output.status.success(), "keygen failed: {output:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

fn settings_file(home: &Path) -> PathBuf {
    home.join(".config/botsignal/settings.toml")
}

/// The platform config directories on macOS and Linux.
fn platform_files(home: &Path) -> [PathBuf; 2] {
    [
        home.join("Library/Application Support/botsignal/settings.toml"),
        home.join("xdg/botsignal/settings.toml"),
    ]
}

// @spec CFG-004, AUTH-005, AUTH-007, CLI-004
#[test]
fn a_fresh_install_creates_the_settings_file_under_dot_config() {
    let home = tempfile::tempdir().unwrap();

    let key = keygen(home.path());

    let path = settings_file(home.path());
    assert!(path.exists(), "{path:?} was not created");
    let settings = botsignal::settings::load_settings(&path);
    assert_eq!(settings.api_key, Some(key));
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "mode is {mode:o}");
    for other in platform_files(home.path()) {
        assert!(!other.exists(), "{other:?} was created");
    }
}

// @spec CFG-004
#[test]
fn a_settings_file_in_the_platform_config_directory_is_ignored() {
    let home = tempfile::tempdir().unwrap();
    let contents = "api_key = \"platform-key\"\n";
    for path in platform_files(home.path()) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, contents).unwrap();
    }

    keygen(home.path());

    assert!(settings_file(home.path()).exists());
    for path in platform_files(home.path()) {
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            contents,
            "{path:?} was changed"
        );
    }
}
