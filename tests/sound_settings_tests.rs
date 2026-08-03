// Tests for Settings `sound` and `sound_overrides` deserialization.

use std::io::Write;

use botsignal::settings::load_settings;

// ---------------------------------------------------------------------------
// Settings parses 'sound' field from TOML
// ---------------------------------------------------------------------------

// @spec CFG-005
#[test]
fn settings_deserializes_named_sound_from_toml() {
    let path = std::env::temp_dir().join("botsignal_test_sound_named.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"sound = \"Ping\"\n")
        .expect("failed to write config");
    drop(file);

    let settings = load_settings(&path);
    assert_eq!(
        settings.sound.as_deref(),
        Some("Ping"),
        "sound should deserialize to 'Ping' when set in config"
    );

    let _ = std::fs::remove_file(&path);
}

// @spec CFG-005
#[test]
fn settings_deserializes_sound_none_from_toml() {
    let path = std::env::temp_dir().join("botsignal_test_sound_none.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"sound = \"none\"\n")
        .expect("failed to write config");
    drop(file);

    let settings = load_settings(&path);
    assert_eq!(
        settings.sound.as_deref(),
        Some("none"),
        "sound should deserialize to 'none' string when set to 'none' in config"
    );

    let _ = std::fs::remove_file(&path);
}

// @spec CFG-005
#[test]
fn settings_deserializes_sound_default_from_toml() {
    let path = std::env::temp_dir().join("botsignal_test_sound_default.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"sound = \"default\"\n")
        .expect("failed to write config");
    drop(file);

    let settings = load_settings(&path);
    assert_eq!(
        settings.sound.as_deref(),
        Some("default"),
        "sound should deserialize to 'default' when set to 'default' in config"
    );

    let _ = std::fs::remove_file(&path);
}

// @spec CFG-005
#[test]
fn settings_deserializes_sound_file_path_from_toml() {
    let path = std::env::temp_dir().join("botsignal_test_sound_filepath.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"sound = \"/path/to/custom.aiff\"\n")
        .expect("failed to write config");
    drop(file);

    let settings = load_settings(&path);
    assert_eq!(
        settings.sound.as_deref(),
        Some("/path/to/custom.aiff"),
        "sound should deserialize to the file path when set to an absolute path in config"
    );

    let _ = std::fs::remove_file(&path);
}

// @spec CFG-005
#[test]
fn settings_sound_defaults_to_none_when_absent() {
    let path = std::env::temp_dir().join("botsignal_test_sound_absent.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"terminal = \"Ghostty\"\n")
        .expect("failed to write config");
    drop(file);

    let settings = load_settings(&path);
    assert!(
        settings.sound.is_none(),
        "sound should default to None when not present in config"
    );

    let _ = std::fs::remove_file(&path);
}

// ---------------------------------------------------------------------------
// Settings parses 'sound_overrides' table from TOML
// ---------------------------------------------------------------------------

// @spec CFG-005
#[test]
fn settings_deserializes_sound_overrides_table_from_toml() {
    let path = std::env::temp_dir().join("botsignal_test_sound_overrides.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(
        b"sound = \"default\"\n\
          [sound_overrides]\n\
          stop = \"Hero\"\n\
          permission_prompt = \"Ping\"\n",
    )
    .expect("failed to write config");
    drop(file);

    let settings = load_settings(&path);
    let overrides = settings
        .sound_overrides
        .as_ref()
        .expect("sound_overrides should be Some when [sound_overrides] table is present in config");

    assert_eq!(
        overrides.get("stop").map(String::as_str),
        Some("Hero"),
        "sound_overrides should map 'stop' to 'Hero'"
    );
    assert_eq!(
        overrides.get("permission_prompt").map(String::as_str),
        Some("Ping"),
        "sound_overrides should map 'permission_prompt' to 'Ping'"
    );

    let _ = std::fs::remove_file(&path);
}

// @spec CFG-005
#[test]
fn settings_sound_overrides_defaults_to_none_when_absent() {
    let path = std::env::temp_dir().join("botsignal_test_sound_overrides_absent.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"sound = \"default\"\n")
        .expect("failed to write config");
    drop(file);

    let settings = load_settings(&path);
    assert!(
        settings.sound_overrides.is_none(),
        "sound_overrides should default to None when [sound_overrides] table is absent"
    );

    let _ = std::fs::remove_file(&path);
}

// @spec CFG-005
#[test]
fn settings_sound_overrides_accepts_file_paths() {
    let path = std::env::temp_dir().join("botsignal_test_sound_overrides_paths.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(
        b"[sound_overrides]\n\
          task_complete = \"/home/user/sounds/done.aiff\"\n",
    )
    .expect("failed to write config");
    drop(file);

    let settings = load_settings(&path);
    let overrides = settings
        .sound_overrides
        .as_ref()
        .expect("sound_overrides should be Some when [sound_overrides] table is present");

    assert_eq!(
        overrides.get("task_complete").map(String::as_str),
        Some("/home/user/sounds/done.aiff"),
        "sound_overrides should store absolute file paths as-is"
    );

    let _ = std::fs::remove_file(&path);
}

// @spec CFG-005
#[test]
fn settings_sound_overrides_supports_none_value_to_silence_type() {
    let path = std::env::temp_dir().join("botsignal_test_sound_overrides_silence.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(
        b"sound = \"Ping\"\n\
          [sound_overrides]\n\
          task_complete = \"none\"\n",
    )
    .expect("failed to write config");
    drop(file);

    let settings = load_settings(&path);
    let overrides = settings
        .sound_overrides
        .as_ref()
        .expect("sound_overrides should be Some when [sound_overrides] table is present");

    assert_eq!(
        overrides.get("task_complete").map(String::as_str),
        Some("none"),
        "sound_overrides should allow 'none' to silence a specific notification type"
    );

    let _ = std::fs::remove_file(&path);
}
