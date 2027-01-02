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

    let key = ensure_api_key(&path).unwrap();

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

    let key = ensure_api_key(&path).unwrap();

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

    let key = ensure_api_key(&path).unwrap();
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

    let new_key = regenerate_api_key(&path).unwrap();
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

    let key = regenerate_api_key(&path).unwrap();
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

    let key = ensure_api_key(&path).unwrap();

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

    let key = regenerate_api_key(&path).unwrap();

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

    let key = regenerate_api_key(&path).unwrap();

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

    ensure_api_key(&path).unwrap();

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

    regenerate_api_key(&path).unwrap();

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
// Atomic write tests (AUTH-022, AUTH-023): the writer must stage the new
// content in a temp file and rename it over the target, resolving symlinks
// first and leaving no trace on failure.
// ---------------------------------------------------------------------------

// @spec AUTH-022
#[cfg(unix)]
#[test]
fn regenerate_api_key_follows_a_dangling_symlink_to_create_its_target() {
    let dir = tempfile::tempdir().unwrap();
    // The symlink's target does not exist yet: this is the case the old `open(O_CREAT)`
    // handled for free (it follows a symlink and creates the target), and that
    // `resolve_symlinks` must keep handling rather than replacing the symlink itself.
    let real_path = dir.path().join("real-settings.toml");
    let link_path = dir.path().join("settings.toml");
    std::os::unix::fs::symlink(&real_path, &link_path).expect("failed to create symlink");

    let new_key = regenerate_api_key(&link_path).unwrap();

    assert!(
        std::fs::symlink_metadata(&link_path)
            .expect("settings.toml should still exist")
            .file_type()
            .is_symlink(),
        "a dangling symlink must not be replaced by a plain file"
    );
    assert!(
        real_path.is_file() && !real_path.is_symlink(),
        "the symlink's target must be created as a real file"
    );
    let settings = load_settings(&real_path);
    assert_eq!(settings.api_key.as_deref(), Some(new_key.as_str()));
}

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

    let new_key = regenerate_api_key(&link_path).unwrap();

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
#[cfg(unix)]
#[test]
fn regenerate_api_key_replaces_via_rename_rather_than_truncating_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, "api_key = \"old-key\"\n").expect("failed to write config");

    // A handle opened before the write stays pointed at the pre-write inode. A rename-based
    // replace leaves that inode (now unlinked from the directory) with its original bytes
    // intact; an in-place truncate-then-write would instead surface the new bytes through
    // this same handle, since it would be the same inode being modified.
    let mut old_handle = std::fs::File::open(&path).expect("failed to open existing file");

    let new_key = regenerate_api_key(&path).unwrap();
    assert_ne!(new_key, "old-key");

    use std::io::Read;
    let mut seen_through_old_handle = String::new();
    old_handle
        .read_to_string(&mut seen_through_old_handle)
        .expect("failed to read through the pre-write handle");
    assert_eq!(
        seen_through_old_handle, "api_key = \"old-key\"\n",
        "a rename-based replace must leave a handle opened before the write seeing the \
         complete old content, not the new one"
    );
}

// @spec AUTH-022
#[test]
fn ensure_api_key_leaves_no_temporary_file_behind_after_a_successful_write() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");

    ensure_api_key(&path).unwrap();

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

    let result = regenerate_api_key(&path);

    assert!(
        result.is_err(),
        "a write that cannot complete must not silently succeed"
    );
    let error = result.unwrap_err();
    assert!(
        error.contains("unchanged"),
        "the error should say the existing file was left untouched, got: {error}"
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

// @spec AUTH-023
#[cfg(unix)]
#[test]
fn a_staging_failure_leaves_the_real_settings_content_untouched() {
    let dir = tempfile::tempdir().unwrap();
    // The staging name (`.{name}.tmp-<pid>-<suffix>`) is always longer than `name`. A name
    // within NAME_MAX (255 bytes on the filesystems this runs on) whose staging name is not
    // forces the *staging* open (the disk-full case this PR exists for) to fail with
    // ENAMETOOLONG, deterministically and without relying on permission checks that root
    // bypasses, while the real settings file's own (shorter) name stays valid.
    let long_name = "a".repeat(250);
    let path = dir.path().join(&long_name);
    std::fs::write(&path, "api_key = \"old-key\"\nterminal = \"Ghostty\"\n")
        .expect("failed to write config");

    let result = regenerate_api_key(&path);

    assert!(
        result.is_err(),
        "a write whose staging file cannot even be created must not silently succeed"
    );
    let error = result.unwrap_err();
    assert!(
        error.contains("unchanged"),
        "the error should say the existing file was left untouched, got: {error}"
    );

    let settings = load_settings(&path);
    assert_eq!(
        settings.api_key.as_deref(),
        Some("old-key"),
        "the real settings content must survive a staging failure, not just the rename failure"
    );
    assert_eq!(settings.terminal, "Ghostty");
}

// @spec AUTH-024
#[test]
fn write_api_key_does_not_silently_discard_a_settings_file_it_cannot_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    // Invalid UTF-8 makes `read_to_string` fail with something other than `NotFound`,
    // exercising the same "existing content could not be read" branch a permission error
    // would, without depending on permission checks that root bypasses.
    std::fs::write(&path, [0xFF, 0xFE, b'x']).expect("failed to write config");

    let result = regenerate_api_key(&path);

    assert!(
        result.is_err(),
        "a settings file that cannot be read must not be silently replaced"
    );
    let on_disk = std::fs::read(&path).expect("failed to read config file");
    assert_eq!(
        on_disk,
        vec![0xFF, 0xFE, b'x'],
        "the unreadable file's bytes must be left exactly as they were"
    );
}

// ---------------------------------------------------------------------------
// A settings file that can't be used is never overwritten, whichever function
// was going to write the key.
// ---------------------------------------------------------------------------

type KeyWriter = fn(&std::path::Path) -> Result<String, String>;
const KEY_WRITERS: [(&str, KeyWriter); 2] = [
    ("ensure_api_key", ensure_api_key),
    ("regenerate_api_key", regenerate_api_key),
];

// @spec AUTH-024, AUTH-025
#[test]
fn an_unusable_settings_file_is_an_error_and_stays_as_it_is() {
    let contents: [&[u8]; 4] = [
        b"this is not valid toml [][[]",
        b"api_key = \"mine\"\nbranch_pattern = \"git:\\((x)\\)\"\n",
        b"api_key = \"mine\"\nport = \"not a number\"\n",
        b"api_key = \"mine\" # \xFF is not UTF-8\n",
    ];
    for (name, writer) in KEY_WRITERS {
        for content in contents {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("settings.toml");
            std::fs::write(&path, content).unwrap();

            let error = writer(&path).expect_err(name);

            let shown = String::from_utf8_lossy(content);
            assert!(error.contains("settings.toml"), "{name}: {error}");
            assert_eq!(std::fs::read(&path).unwrap(), content, "{name}: {shown}");
            let files = std::fs::read_dir(dir.path()).unwrap().count();
            assert_eq!(files, 1, "{name}: {shown}: a staging file was left");
        }
    }
}

// @spec AUTH-025
#[cfg(unix)]
#[test]
fn an_unparseable_file_behind_a_symlink_stays_as_it_is() {
    for (name, writer) in KEY_WRITERS {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real.toml");
        let link = dir.path().join("settings.toml");
        std::fs::write(&real, "{{not valid toml}}").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();

        writer(&link).expect_err(name);

        assert_eq!(std::fs::read_link(&link).unwrap(), real, "{name}");
        let content = std::fs::read_to_string(&real).unwrap();
        assert_eq!(content, "{{not valid toml}}", "{name}");
    }
}

// @spec AUTH-023
#[cfg(unix)]
#[test]
fn a_failed_write_is_an_error() {
    use std::os::unix::fs::PermissionsExt;
    for (name, writer) in KEY_WRITERS {
        // The second path's directory has to be created first.
        for file in ["settings.toml", "new/settings.toml"] {
            let dir = tempfile::tempdir().unwrap();
            let read_only = std::fs::Permissions::from_mode(0o500);
            std::fs::set_permissions(dir.path(), read_only).unwrap();

            let error = writer(&dir.path().join(file)).expect_err(name);

            assert!(error.contains(file), "{name}: {error}");
            assert!(error.contains("unchanged"), "{name}: {error}");
        }
    }
}
