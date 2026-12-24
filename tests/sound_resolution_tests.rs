// Tests for `get_sound_for_type()` resolution logic.

use std::io::Write;
use std::sync::Mutex;

use botsignal::settings::get_sound_for_type;

// Serialize all env-var-dependent tests so they don't race when cargo runs
// tests in parallel within this integration-test binary.
static ENV_MUTEX: Mutex<()> = Mutex::new(());

// ---------------------------------------------------------------------------
// get_sound_for_type returns None when nothing configured
// ---------------------------------------------------------------------------

// @spec CFG-020
#[test]
fn get_sound_for_type_returns_none_when_no_config_no_env_no_override() {
    let _lock = ENV_MUTEX.lock().unwrap();
    let path = std::env::temp_dir().join("botsignal_test_sound_res_nothing.toml");
    // Write a config with no sound fields at all
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"terminal = \"Ghostty\"\n")
        .expect("failed to write config");
    drop(file);

    // Ensure env var is not set for this test
    let prev = std::env::var("BOTSIGNAL_SOUND").ok();
    unsafe {
        std::env::remove_var("BOTSIGNAL_SOUND");
    }

    let result = get_sound_for_type(&path, Some("task_complete"));

    // Restore env var
    if let Some(val) = prev {
        unsafe {
            std::env::set_var("BOTSIGNAL_SOUND", val);
        }
    }

    assert!(
        result.is_none(),
        "get_sound_for_type should return None when no sound is configured anywhere"
    );

    let _ = std::fs::remove_file(&path);
}

// @spec CFG-020
#[test]
fn get_sound_for_type_returns_none_with_no_notification_type_and_no_config() {
    let _lock = ENV_MUTEX.lock().unwrap();
    let path = std::env::temp_dir().join("botsignal_test_sound_res_nothing_no_type.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"terminal = \"Terminal\"\n")
        .expect("failed to write config");
    drop(file);

    let prev = std::env::var("BOTSIGNAL_SOUND").ok();
    unsafe {
        std::env::remove_var("BOTSIGNAL_SOUND");
    }

    let result = get_sound_for_type(&path, None);

    if let Some(val) = prev {
        unsafe {
            std::env::set_var("BOTSIGNAL_SOUND", val);
        }
    }

    assert!(
        result.is_none(),
        "get_sound_for_type should return None when notification_type is None and nothing configured"
    );

    let _ = std::fs::remove_file(&path);
}

// ---------------------------------------------------------------------------
// get_sound_for_type returns default sound when no override
// ---------------------------------------------------------------------------

// @spec CFG-019
#[test]
fn get_sound_for_type_returns_default_sound_when_no_per_type_override() {
    let _lock = ENV_MUTEX.lock().unwrap();
    let path = std::env::temp_dir().join("botsignal_test_sound_res_default.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"sound = \"Ping\"\n")
        .expect("failed to write config");
    drop(file);

    let prev = std::env::var("BOTSIGNAL_SOUND").ok();
    unsafe {
        std::env::remove_var("BOTSIGNAL_SOUND");
    }

    let result = get_sound_for_type(&path, Some("task_complete"));

    if let Some(val) = prev {
        unsafe {
            std::env::set_var("BOTSIGNAL_SOUND", val);
        }
    }

    assert_eq!(
        result.as_deref(),
        Some("Ping"),
        "get_sound_for_type should return the default sound when no per-type override exists"
    );

    let _ = std::fs::remove_file(&path);
}

// @spec CFG-019
#[test]
fn get_sound_for_type_returns_default_sound_when_notification_type_is_none() {
    let _lock = ENV_MUTEX.lock().unwrap();
    let path = std::env::temp_dir().join("botsignal_test_sound_res_default_no_type.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"sound = \"Glass\"\n")
        .expect("failed to write config");
    drop(file);

    let prev = std::env::var("BOTSIGNAL_SOUND").ok();
    unsafe {
        std::env::remove_var("BOTSIGNAL_SOUND");
    }

    let result = get_sound_for_type(&path, None);

    if let Some(val) = prev {
        unsafe {
            std::env::set_var("BOTSIGNAL_SOUND", val);
        }
    }

    assert_eq!(
        result.as_deref(),
        Some("Glass"),
        "get_sound_for_type should return the default sound even when notification_type is None"
    );

    let _ = std::fs::remove_file(&path);
}

// @spec CFG-019
#[test]
fn get_sound_for_type_returns_default_sound_when_no_matching_override() {
    let _lock = ENV_MUTEX.lock().unwrap();
    let path = std::env::temp_dir().join("botsignal_test_sound_res_default_no_match.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(
        b"sound = \"Hero\"\n\
          [sound_overrides]\n\
          stop = \"Ping\"\n",
    )
    .expect("failed to write config");
    drop(file);

    let prev = std::env::var("BOTSIGNAL_SOUND").ok();
    unsafe {
        std::env::remove_var("BOTSIGNAL_SOUND");
    }

    // "task_complete" has no override; should fall through to default
    let result = get_sound_for_type(&path, Some("task_complete"));

    if let Some(val) = prev {
        unsafe {
            std::env::set_var("BOTSIGNAL_SOUND", val);
        }
    }

    assert_eq!(
        result.as_deref(),
        Some("Hero"),
        "get_sound_for_type should return the default sound when notification_type has no matching override"
    );

    let _ = std::fs::remove_file(&path);
}

// ---------------------------------------------------------------------------
// get_sound_for_type returns per-type override
// ---------------------------------------------------------------------------

// @spec CFG-017
#[test]
fn get_sound_for_type_returns_per_type_override_when_present() {
    let _lock = ENV_MUTEX.lock().unwrap();
    let path = std::env::temp_dir().join("botsignal_test_sound_res_override.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(
        b"sound = \"default\"\n\
          [sound_overrides]\n\
          stop = \"Hero\"\n\
          permission_prompt = \"Ping\"\n",
    )
    .expect("failed to write config");
    drop(file);

    let prev = std::env::var("BOTSIGNAL_SOUND").ok();
    unsafe {
        std::env::remove_var("BOTSIGNAL_SOUND");
    }

    let result = get_sound_for_type(&path, Some("stop"));

    if let Some(val) = prev {
        unsafe {
            std::env::set_var("BOTSIGNAL_SOUND", val);
        }
    }

    assert_eq!(
        result.as_deref(),
        Some("Hero"),
        "get_sound_for_type should return per-type override 'Hero' for 'stop' notification type"
    );

    let _ = std::fs::remove_file(&path);
}

// @spec CFG-017
#[test]
fn get_sound_for_type_override_takes_precedence_over_default() {
    let _lock = ENV_MUTEX.lock().unwrap();
    let path = std::env::temp_dir().join("botsignal_test_sound_res_override_wins.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(
        b"sound = \"Glass\"\n\
          [sound_overrides]\n\
          permission_prompt = \"Ping\"\n",
    )
    .expect("failed to write config");
    drop(file);

    let prev = std::env::var("BOTSIGNAL_SOUND").ok();
    unsafe {
        std::env::remove_var("BOTSIGNAL_SOUND");
    }

    let result = get_sound_for_type(&path, Some("permission_prompt"));

    if let Some(val) = prev {
        unsafe {
            std::env::set_var("BOTSIGNAL_SOUND", val);
        }
    }

    assert_eq!(
        result.as_deref(),
        Some("Ping"),
        "per-type override should take precedence over the default sound"
    );

    let _ = std::fs::remove_file(&path);
}

// @spec CFG-017
#[test]
fn get_sound_for_type_override_none_silences_notification_type() {
    let _lock = ENV_MUTEX.lock().unwrap();
    let path = std::env::temp_dir().join("botsignal_test_sound_res_override_silent.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(
        b"sound = \"Ping\"\n\
          [sound_overrides]\n\
          task_complete = \"none\"\n",
    )
    .expect("failed to write config");
    drop(file);

    let prev = std::env::var("BOTSIGNAL_SOUND").ok();
    unsafe {
        std::env::remove_var("BOTSIGNAL_SOUND");
    }

    let result = get_sound_for_type(&path, Some("task_complete"));

    if let Some(val) = prev {
        unsafe {
            std::env::set_var("BOTSIGNAL_SOUND", val);
        }
    }

    assert_eq!(
        result.as_deref(),
        Some("none"),
        "per-type override of 'none' should be returned to indicate silence for that type"
    );

    let _ = std::fs::remove_file(&path);
}

// ---------------------------------------------------------------------------
// get_sound_for_type uses BOTSIGNAL_SOUND env var
// ---------------------------------------------------------------------------

// @spec CFG-018
#[test]
fn get_sound_for_type_uses_botsignal_sound_env_var_when_set() {
    let _lock = ENV_MUTEX.lock().unwrap();
    let path = std::env::temp_dir().join("botsignal_test_sound_res_env.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"terminal = \"Ghostty\"\n")
        .expect("failed to write config");
    drop(file);

    let prev = std::env::var("BOTSIGNAL_SOUND").ok();
    unsafe {
        std::env::set_var("BOTSIGNAL_SOUND", "Glass");
    }

    let result = get_sound_for_type(&path, Some("task_complete"));

    // Always restore
    match prev {
        Some(val) => unsafe { std::env::set_var("BOTSIGNAL_SOUND", val) },
        None => unsafe { std::env::remove_var("BOTSIGNAL_SOUND") },
    }

    assert_eq!(
        result.as_deref(),
        Some("Glass"),
        "BOTSIGNAL_SOUND env var should be used as the sound when no config sound is set"
    );

    let _ = std::fs::remove_file(&path);
}

// @spec CFG-018
#[test]
fn get_sound_for_type_env_var_takes_precedence_over_config_sound() {
    let _lock = ENV_MUTEX.lock().unwrap();
    let path = std::env::temp_dir().join("botsignal_test_sound_res_env_over_config.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"sound = \"Ping\"\n")
        .expect("failed to write config");
    drop(file);

    let prev = std::env::var("BOTSIGNAL_SOUND").ok();
    unsafe {
        std::env::set_var("BOTSIGNAL_SOUND", "Hero");
    }

    let result = get_sound_for_type(&path, Some("task_complete"));

    match prev {
        Some(val) => unsafe { std::env::set_var("BOTSIGNAL_SOUND", val) },
        None => unsafe { std::env::remove_var("BOTSIGNAL_SOUND") },
    }

    assert_eq!(
        result.as_deref(),
        Some("Hero"),
        "BOTSIGNAL_SOUND env var should take precedence over the 'sound' config key"
    );

    let _ = std::fs::remove_file(&path);
}

// @spec CFG-021
#[test]
fn get_sound_for_type_per_type_override_takes_precedence_over_env_var() {
    let _lock = ENV_MUTEX.lock().unwrap();
    let path = std::env::temp_dir().join("botsignal_test_sound_res_override_over_env.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(
        b"sound = \"default\"\n\
          [sound_overrides]\n\
          stop = \"Hero\"\n",
    )
    .expect("failed to write config");
    drop(file);

    let prev = std::env::var("BOTSIGNAL_SOUND").ok();
    unsafe {
        std::env::set_var("BOTSIGNAL_SOUND", "Glass");
    }

    let result = get_sound_for_type(&path, Some("stop"));

    match prev {
        Some(val) => unsafe { std::env::set_var("BOTSIGNAL_SOUND", val) },
        None => unsafe { std::env::remove_var("BOTSIGNAL_SOUND") },
    }

    assert_eq!(
        result.as_deref(),
        Some("Hero"),
        "per-type override should take precedence over BOTSIGNAL_SOUND env var"
    );

    let _ = std::fs::remove_file(&path);
}

// @spec CFG-018
#[test]
fn get_sound_for_type_env_var_used_when_no_matching_per_type_override() {
    let _lock = ENV_MUTEX.lock().unwrap();
    let path = std::env::temp_dir().join("botsignal_test_sound_res_env_fallback.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(
        b"[sound_overrides]\n\
          stop = \"Hero\"\n",
    )
    .expect("failed to write config");
    drop(file);

    let prev = std::env::var("BOTSIGNAL_SOUND").ok();
    unsafe {
        std::env::set_var("BOTSIGNAL_SOUND", "Ping");
    }

    // "task_complete" has no override; env var should be used
    let result = get_sound_for_type(&path, Some("task_complete"));

    match prev {
        Some(val) => unsafe { std::env::set_var("BOTSIGNAL_SOUND", val) },
        None => unsafe { std::env::remove_var("BOTSIGNAL_SOUND") },
    }

    assert_eq!(
        result.as_deref(),
        Some("Ping"),
        "BOTSIGNAL_SOUND env var should be used when no per-type override matches"
    );

    let _ = std::fs::remove_file(&path);
}
