use std::io::Write;

#[cfg(unix)]
use botsignal::settings::check_config_permissions;
use botsignal::settings::{ensure_api_key, get_bind_address, load_settings, regenerate_api_key};

// ---------------------------------------------------------------------------
// Test Settings struct deserializes api_key and bind fields from TOML
// ---------------------------------------------------------------------------

// @spec CFG-005
#[test]
fn settings_deserializes_api_key_and_bind_from_toml() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"api_key = \"abc123\"\nbind = \"0.0.0.0\"\n")
        .expect("failed to write config");
    drop(file);

    let settings = load_settings(&path);
    assert_eq!(
        settings.api_key.as_deref(),
        Some("abc123"),
        "api_key should be deserialized from TOML"
    );
    assert_eq!(
        settings.bind.as_deref(),
        Some("0.0.0.0"),
        "bind should be deserialized from TOML"
    );
}

// @spec CFG-005
#[test]
fn settings_defaults_api_key_and_bind_to_none_when_absent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"terminal = \"Ghostty\"\n")
        .expect("failed to write config");
    drop(file);

    let settings = load_settings(&path);
    assert!(
        settings.api_key.is_none(),
        "api_key should default to None when not in config"
    );
    assert!(
        settings.bind.is_none(),
        "bind should default to None when not in config"
    );
}

// ---------------------------------------------------------------------------
// Test ensure_api_key() generates key when missing from config
// ---------------------------------------------------------------------------

// @spec AUTH-004, AUTH-001
#[test]
fn ensure_api_key_generates_key_when_missing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"terminal = \"Ghostty\"\n")
        .expect("failed to write config");
    drop(file);

    let key = ensure_api_key(&path);

    // Key should be a 64-character hex string
    assert_eq!(key.len(), 64, "generated key should be 64 characters long");
    assert!(
        key.chars().all(|c| c.is_ascii_hexdigit()),
        "generated key should be a valid hex string"
    );

    // Key should now be persisted in the file
    let content = std::fs::read_to_string(&path).expect("failed to read config file");
    assert!(
        content.contains(&format!("api_key = \"{}\"", key)),
        "generated key should be written to config file"
    );
}

// @spec AUTH-005
#[test]
fn ensure_api_key_creates_file_when_missing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");

    let key = ensure_api_key(&path);

    assert_eq!(key.len(), 64, "generated key should be 64 characters long");
    assert!(
        key.chars().all(|c| c.is_ascii_hexdigit()),
        "generated key should be a valid hex string"
    );
    assert!(path.exists(), "config file should be created");
}

// ---------------------------------------------------------------------------
// Test ensure_api_key() returns existing key from config
// ---------------------------------------------------------------------------

// @spec AUTH-003
#[test]
fn ensure_api_key_returns_existing_key() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"api_key = \"existing-key-abc123\"\n")
        .expect("failed to write config");
    drop(file);

    let key = ensure_api_key(&path);
    assert_eq!(
        key, "existing-key-abc123",
        "ensure_api_key should return the existing key unchanged"
    );
}

// ---------------------------------------------------------------------------
// Test get_bind_address() follows precedence (env > config > default)
// ---------------------------------------------------------------------------

// @spec CFG-012
#[test]
fn get_bind_address_returns_default_when_no_config_and_no_env() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");

    let addr = get_bind_address(&path, None);
    assert_eq!(
        addr, "127.0.0.1",
        "default bind address should be 127.0.0.1"
    );
}

// @spec CFG-012
#[test]
fn get_bind_address_reads_from_config_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"bind = \"0.0.0.0\"\n")
        .expect("failed to write config");
    drop(file);

    let addr = get_bind_address(&path, None);
    assert_eq!(
        addr, "0.0.0.0",
        "get_bind_address should read bind from config file"
    );
}

// @spec CFG-012
#[test]
fn get_bind_address_env_override_takes_precedence() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"bind = \"0.0.0.0\"\n")
        .expect("failed to write config");
    drop(file);

    let addr = get_bind_address(&path, Some("192.168.1.100"));
    assert_eq!(
        addr, "192.168.1.100",
        "env override should take precedence over config file value"
    );
}

// ---------------------------------------------------------------------------
// Permission check tests (Unix only)
// ---------------------------------------------------------------------------

// @spec AUTH-010
#[cfg(unix)]
#[test]
fn check_config_permissions_rejects_group_readable() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"api_key = \"secret\"\n")
        .expect("failed to write config");
    drop(file);

    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))
        .expect("failed to set permissions");

    let result = check_config_permissions(&path);
    assert!(result.is_err(), "mode 644 should be rejected");
    let msg = result.unwrap_err();
    assert!(msg.contains("chmod 600"), "error should suggest chmod 600");
}

// @spec AUTH-010
#[cfg(unix)]
#[test]
fn check_config_permissions_accepts_owner_only() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"api_key = \"secret\"\n")
        .expect("failed to write config");
    drop(file);

    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
        .expect("failed to set permissions");

    let result = check_config_permissions(&path);
    assert!(result.is_ok(), "mode 600 should be accepted");
}

// ---------------------------------------------------------------------------
// regenerate_api_key() tests
// ---------------------------------------------------------------------------

// @spec AUTH-006
#[test]
fn regenerate_api_key_replaces_existing_key() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    std::fs::write(
        &path,
        "api_key = \"old-key-value\"\nterminal = \"Ghostty\"\n",
    )
    .expect("failed to write config");

    let new_key = regenerate_api_key(&path);
    assert_ne!(new_key, "old-key-value");
    assert_eq!(
        new_key.len(),
        64,
        "generated key should be 64 characters long"
    );

    let settings = load_settings(&path);
    assert_eq!(settings.api_key.as_deref(), Some(new_key.as_str()));
    assert_eq!(
        settings.terminal, "Ghostty",
        "unrelated keys must survive rotation"
    );
}

// @spec AUTH-006, AUTH-005
#[test]
fn regenerate_api_key_creates_file_when_missing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");

    let key = regenerate_api_key(&path);
    assert_eq!(key.len(), 64, "generated key should be 64 characters long");
    assert!(path.exists(), "config file should be created");

    let settings = load_settings(&path);
    assert_eq!(settings.api_key.as_deref(), Some(key.as_str()));
}

// ---------------------------------------------------------------------------
// TOML-safe write tests (AUTH-021): the writer must not corrupt existing
// content, whether by landing the new key inside a trailing table or by
// clobbering a similarly-named key.
// ---------------------------------------------------------------------------

// @spec AUTH-021, AUTH-004
#[test]
fn ensure_api_key_does_not_corrupt_trailing_table() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    std::fs::write(
        &path,
        "terminal = \"Ghostty\"\n\n[sound_overrides]\nstop = \"Glass\"\n",
    )
    .expect("failed to write config");

    let key = ensure_api_key(&path);

    // The settings file must still parse, and every prior value (including
    // the table that used to trail the file) must survive intact.
    let settings = load_settings(&path);
    assert_eq!(settings.api_key.as_deref(), Some(key.as_str()));
    assert_eq!(settings.terminal, "Ghostty");
    let overrides = settings
        .sound_overrides
        .expect("sound_overrides table must survive the write");
    assert_eq!(overrides.get("stop").map(String::as_str), Some("Glass"));
}

// @spec AUTH-021, AUTH-006
#[test]
fn regenerate_api_key_does_not_corrupt_trailing_table() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    std::fs::write(
        &path,
        "api_key = \"old-key\"\n\n[sound_overrides]\nstop = \"Glass\"\n",
    )
    .expect("failed to write config");

    let key = regenerate_api_key(&path);

    let settings = load_settings(&path);
    assert_eq!(settings.api_key.as_deref(), Some(key.as_str()));
    let overrides = settings
        .sound_overrides
        .expect("sound_overrides table must survive rotation");
    assert_eq!(overrides.get("stop").map(String::as_str), Some("Glass"));
}

// @spec AUTH-021
#[test]
fn regenerate_api_key_does_not_clobber_similarly_named_key() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    std::fs::write(
        &path,
        "api_key = \"old-key\"\napi_key_backup = \"do-not-touch\"\n",
    )
    .expect("failed to write config");

    let key = regenerate_api_key(&path);

    let content = std::fs::read_to_string(&path).expect("failed to read config file");
    assert!(
        content.contains("api_key_backup = \"do-not-touch\""),
        "an unrelated key with a similar name must not be rewritten"
    );
    let settings = load_settings(&path);
    assert_eq!(settings.api_key.as_deref(), Some(key.as_str()));
}

// ---------------------------------------------------------------------------
// Secrets-file permission tests (AUTH-007, Unix only): the writer must force
// 0600 at write time rather than relying on the process umask.
// ---------------------------------------------------------------------------

// @spec AUTH-007
#[cfg(unix)]
#[test]
fn ensure_api_key_creates_file_with_0600_permissions() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");

    ensure_api_key(&path);

    let mode = std::fs::metadata(&path)
        .expect("failed to stat config file")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(
        mode, 0o600,
        "config file created by ensure_api_key must be mode 600"
    );
}

// @spec AUTH-007
#[cfg(unix)]
#[test]
fn regenerate_api_key_forces_0600_on_a_preexisting_looser_file() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, "api_key = \"old-key\"\n").expect("failed to write config");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))
        .expect("failed to set permissions");

    regenerate_api_key(&path);

    let mode = std::fs::metadata(&path)
        .expect("failed to stat config file")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(
        mode, 0o600,
        "regenerate_api_key must force 0600 even on a file that previously had looser permissions"
    );
}

// ---------------------------------------------------------------------------
// Parse-failure fallback (AUTH-021): an already-corrupt settings file must
// not cause the write to fail outright. The fallback necessarily loses the
// file's other settings (there is nothing valid to preserve), but the write
// itself must still succeed and leave a valid, loadable file behind.
// ---------------------------------------------------------------------------

// @spec AUTH-021
#[test]
fn regenerate_api_key_recovers_from_unparseable_existing_content() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, "this is not valid toml [][[]").expect("failed to write config");

    let key = regenerate_api_key(&path);

    let settings = load_settings(&path);
    assert_eq!(
        settings.api_key.as_deref(),
        Some(key.as_str()),
        "the key must still be persisted and loadable even though the prior content was unparseable"
    );
}

// @spec AUTH-021
#[test]
fn ensure_api_key_recovers_from_unparseable_existing_content() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, "{{not valid toml}}").expect("failed to write config");

    let key = ensure_api_key(&path);

    let settings = load_settings(&path);
    assert_eq!(
        settings.api_key.as_deref(),
        Some(key.as_str()),
        "the key must still be persisted and loadable even though the prior content was unparseable"
    );
}

// ---------------------------------------------------------------------------
// Atomic write tests (AUTH-022, AUTH-023): the writer must stage the new
// content in a temp file and rename it over the target, resolving symlinks
// first and leaving no trace on failure.
// ---------------------------------------------------------------------------

// @spec AUTH-022
#[cfg(unix)]
#[test]
fn regenerate_api_key_replaces_a_symlinked_settings_file_at_its_real_target() {
    let dir = tempfile::tempdir().unwrap();
    let real_dir = dir.path().join("real");
    std::fs::create_dir(&real_dir).expect("failed to create real dir");
    let real_path = real_dir.join("settings.toml");
    std::fs::write(
        &real_path,
        "api_key = \"old-key\"\nterminal = \"Ghostty\"\n",
    )
    .expect("failed to write config");

    let link_path = dir.path().join("settings.toml");
    std::os::unix::fs::symlink(&real_path, &link_path).expect("failed to create symlink");

    let new_key = regenerate_api_key(&link_path);

    assert!(
        std::fs::symlink_metadata(&link_path)
            .expect("settings.toml should still exist")
            .file_type()
            .is_symlink(),
        "the symlink itself must not be replaced by a plain file"
    );
    let target = std::fs::read_link(&link_path).expect("failed to read symlink target");
    assert_eq!(
        target, real_path,
        "the symlink must still point at the real settings file"
    );

    let settings = load_settings(&real_path);
    assert_eq!(
        settings.api_key.as_deref(),
        Some(new_key.as_str()),
        "the new key must be written to the symlink's real target"
    );
    assert_eq!(
        settings.terminal, "Ghostty",
        "unrelated keys in the real target must survive rotation"
    );
}

// @spec AUTH-022
#[test]
fn ensure_api_key_leaves_no_temporary_file_behind_after_a_successful_write() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");

    ensure_api_key(&path);

    let entries: Vec<_> = std::fs::read_dir(dir.path())
        .expect("failed to read temp dir")
        .map(|e| e.expect("dir entry").file_name())
        .collect();
    assert_eq!(
        entries,
        vec![std::ffi::OsString::from("settings.toml")],
        "no staging file should remain next to the settings file after a successful write"
    );
}

// @spec AUTH-023
#[cfg(unix)]
#[test]
fn a_write_that_cannot_be_completed_leaves_the_existing_settings_untouched() {
    let dir = tempfile::tempdir().unwrap();
    // A directory in place of the settings file makes the final rename fail
    // (renaming a plain file onto a directory is rejected by the OS) without
    // relying on permission checks, which root bypasses.
    let path = dir.path().join("settings.toml");
    std::fs::create_dir(&path).expect("failed to create directory stand-in");

    let result = std::panic::catch_unwind(|| regenerate_api_key(&path));

    assert!(
        result.is_err(),
        "a write that cannot complete must not silently succeed"
    );
    let panic_msg = result
        .unwrap_err()
        .downcast_ref::<String>()
        .cloned()
        .unwrap_or_default();
    assert!(
        panic_msg.contains("not modified"),
        "the error should say the existing file was left untouched, got: {panic_msg}"
    );

    assert!(
        path.is_dir(),
        "the original (the directory stand-in) must be left exactly as it was"
    );
    let entries: Vec<_> = std::fs::read_dir(dir.path())
        .expect("failed to read temp dir")
        .map(|e| e.expect("dir entry").file_name())
        .collect();
    assert_eq!(
        entries,
        vec![std::ffi::OsString::from("settings.toml")],
        "no staging file should be left behind after a failed write"
    );
}
