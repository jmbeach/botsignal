use std::collections::HashMap;
use std::io::Write;
use std::sync::Mutex;
use std::time::SystemTime;

use claudewatch::process_discovery::{discover_sessions_with_processes, ProcessInfo};
use claudewatch::settings::get_terminal_app;

// Global mutex to serialize tests that manipulate environment variables.
static ENV_MUTEX: Mutex<()> = Mutex::new(());

// ---------------------------------------------------------------------------
// cla-gykj: get_terminal_app() returns auto-detected terminal over config
// file value. When auto_detected is Some("Ghostty") and config has
// terminal="kitty", result should be "Ghostty".
// ---------------------------------------------------------------------------

#[test]
fn get_terminal_app_auto_detected_overrides_config_file() {
    let _lock = ENV_MUTEX.lock().unwrap();

    let path = std::env::temp_dir().join(format!(
        "claudewatch_test_auto_over_config_{}.toml",
        std::process::id()
    ));
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"terminal = \"kitty\"\n")
        .expect("failed to write config");
    drop(file);

    // Save and set CLAUDEWATCH_TERMINAL to verify auto_detected beats it too
    let saved_env = std::env::var("CLAUDEWATCH_TERMINAL").ok();
    // SAFETY: protected by ENV_MUTEX; only one test runs at a time.
    unsafe { std::env::set_var("CLAUDEWATCH_TERMINAL", "WezTerm") };

    let app = get_terminal_app(&path, Some("Ghostty"));

    assert_eq!(
        app, "Ghostty",
        "auto-detected terminal should take precedence over both CLAUDEWATCH_TERMINAL and config file value"
    );

    // Restore env
    match saved_env {
        // SAFETY: protected by ENV_MUTEX; only one test runs at a time.
        Some(val) => unsafe { std::env::set_var("CLAUDEWATCH_TERMINAL", val) },
        None => unsafe { std::env::remove_var("CLAUDEWATCH_TERMINAL") },
    }
    let _ = std::fs::remove_file(&path);
}

// ---------------------------------------------------------------------------
// cla-ptok: get_terminal_app() falls back to CLAUDEWATCH_TERMINAL when
// auto_detected is None. Test that when auto_detected is None and
// CLAUDEWATCH_TERMINAL env var is set, the env var value is returned.
// ---------------------------------------------------------------------------

#[test]
fn get_terminal_app_falls_back_to_env_var_when_auto_detected_is_none() {
    let _lock = ENV_MUTEX.lock().unwrap();

    let path = std::env::temp_dir().join(format!(
        "claudewatch_test_env_fallback_{}.toml",
        std::process::id()
    ));
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"terminal = \"kitty\"\n")
        .expect("failed to write config");
    drop(file);

    // Save and set CLAUDEWATCH_TERMINAL
    let saved_env = std::env::var("CLAUDEWATCH_TERMINAL").ok();
    // SAFETY: protected by ENV_MUTEX; only one test runs at a time.
    unsafe { std::env::set_var("CLAUDEWATCH_TERMINAL", "Alacritty") };

    let app = get_terminal_app(&path, None);
    assert_eq!(
        app, "Alacritty",
        "when auto_detected is None, CLAUDEWATCH_TERMINAL env var should be used"
    );

    // Restore env
    match saved_env {
        // SAFETY: protected by ENV_MUTEX; only one test runs at a time.
        Some(val) => unsafe { std::env::set_var("CLAUDEWATCH_TERMINAL", val) },
        None => unsafe { std::env::remove_var("CLAUDEWATCH_TERMINAL") },
    }
    let _ = std::fs::remove_file(&path);
}

// ---------------------------------------------------------------------------
// cla-4dcd: get_terminal_app() falls back to config file when auto_detected
// is None and CLAUDEWATCH_TERMINAL is not set. Config file has
// terminal="Ghostty", result should be "Ghostty".
// ---------------------------------------------------------------------------

#[test]
fn get_terminal_app_falls_back_to_config_when_no_auto_detect_and_no_env() {
    let _lock = ENV_MUTEX.lock().unwrap();

    let path = std::env::temp_dir().join(format!(
        "claudewatch_test_config_fallback_{}.toml",
        std::process::id()
    ));
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"terminal = \"Ghostty\"\n")
        .expect("failed to write config");
    drop(file);

    // Ensure CLAUDEWATCH_TERMINAL is not set
    let saved_env = std::env::var("CLAUDEWATCH_TERMINAL").ok();
    // SAFETY: protected by ENV_MUTEX; only one test runs at a time.
    unsafe { std::env::remove_var("CLAUDEWATCH_TERMINAL") };

    let app = get_terminal_app(&path, None);
    assert_eq!(
        app, "Ghostty",
        "when auto_detected is None and CLAUDEWATCH_TERMINAL is unset, config file value should be used"
    );

    // Restore env
    match saved_env {
        // SAFETY: protected by ENV_MUTEX; only one test runs at a time.
        Some(val) => unsafe { std::env::set_var("CLAUDEWATCH_TERMINAL", val) },
        None => unsafe { std::env::remove_var("CLAUDEWATCH_TERMINAL") },
    }
    let _ = std::fs::remove_file(&path);
}

// ---------------------------------------------------------------------------
// cla-wutm: discover_sessions_with_processes() sets terminal_app for
// non-tmux sessions using detect_terminal_from_env().
// ---------------------------------------------------------------------------

#[test]
fn discover_sessions_sets_terminal_app_for_non_tmux_sessions() {
    let _lock = ENV_MUTEX.lock().unwrap();

    // Save env vars we will touch
    let saved_ghostty = std::env::var("GHOSTTY_RESOURCES_DIR").ok();
    let saved_term_program = std::env::var("TERM_PROGRAM").ok();

    // SAFETY: protected by ENV_MUTEX; only one test runs at a time.
    unsafe { std::env::set_var("GHOSTTY_RESOURCES_DIR", "/usr/share/ghostty") };

    let tmp = std::env::temp_dir().join(format!(
        "claudewatch_test_terminal_detect_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    let project_dir = tmp.join(".claude").join("projects").join("test-project");
    std::fs::create_dir_all(&project_dir).unwrap();

    // Write sessions-index.json
    let index = serde_json::json!({
        "project_path": tmp.to_string_lossy()
    });
    std::fs::write(
        project_dir.join("sessions-index.json"),
        serde_json::to_string(&index).unwrap(),
    )
    .unwrap();

    // Create a session JSONL file
    std::fs::write(project_dir.join("session-test123.jsonl"), "{}\n").unwrap();

    // Create a process that looks like a Claude process in our temp dir (no tmux)
    let processes = vec![ProcessInfo {
        pid: 99999,
        parent_pid: None,
        cwd: tmp.to_string_lossy().to_string(),
        start_time: SystemTime::now(),
    }];

    let empty_pane_map: HashMap<u32, String> = HashMap::new();

    // Override HOME so discover_sessions_with_processes looks in our temp dir
    let saved_home = std::env::var("HOME").ok();
    // SAFETY: protected by ENV_MUTEX; only one test runs at a time.
    unsafe { std::env::set_var("HOME", tmp.to_string_lossy().as_ref()) };

    let sessions = discover_sessions_with_processes(processes, &empty_pane_map);

    if !sessions.is_empty() {
        let session = &sessions[0];
        assert!(
            session.terminal_app.is_some(),
            "non-tmux session should have terminal_app set via detect_terminal_from_env(), \
             but got None."
        );
        assert_eq!(
            session.terminal_app.as_deref(),
            Some("Ghostty"),
            "terminal_app should be 'Ghostty' when GHOSTTY_RESOURCES_DIR is set"
        );
    } else {
        panic!(
            "discover_sessions_with_processes returned no sessions; \
             cannot verify terminal_app is set for non-tmux sessions"
        );
    }

    // Restore env vars
    // SAFETY: protected by ENV_MUTEX; only one test runs at a time.
    match saved_home {
        Some(val) => unsafe { std::env::set_var("HOME", val) },
        None => unsafe { std::env::remove_var("HOME") },
    }
    match saved_ghostty {
        Some(val) => unsafe { std::env::set_var("GHOSTTY_RESOURCES_DIR", val) },
        None => unsafe { std::env::remove_var("GHOSTTY_RESOURCES_DIR") },
    }
    match saved_term_program {
        Some(val) => unsafe { std::env::set_var("TERM_PROGRAM", val) },
        None => unsafe { std::env::remove_var("TERM_PROGRAM") },
    }

    // Clean up temp dir
    let _ = std::fs::remove_dir_all(&tmp);
}
