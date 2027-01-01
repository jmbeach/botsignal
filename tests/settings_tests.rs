mod common;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use botsignal::models::{AppState, NotifyRequest, State};
use botsignal::platform::Platform;
use botsignal::settings::{Settings, get_terminal_app, load_settings, resolve_config_path};

// ---------------------------------------------------------------------------
// Config file location
// ---------------------------------------------------------------------------

// @spec CFG-001
#[test]
fn botsignal_config_names_the_settings_file_even_when_it_does_not_exist() {
    let home = tempfile::tempdir().unwrap();
    let missing = home.path().join("elsewhere/custom.toml");

    let path = resolve_config_path(Some(missing.to_str().unwrap()), Some(home.path()));

    assert_eq!(path, missing);
}

// @spec CFG-004
#[test]
fn the_settings_file_is_under_dot_config_whether_or_not_it_exists() {
    let home = tempfile::tempdir().unwrap();
    let expected = home.path().join(".config/botsignal/settings.toml");

    assert_eq!(resolve_config_path(None, Some(home.path())), expected);
    assert_eq!(resolve_config_path(Some(""), Some(home.path())), expected);

    std::fs::create_dir_all(expected.parent().unwrap()).unwrap();
    std::fs::write(&expected, "").unwrap();
    assert_eq!(resolve_config_path(None, Some(home.path())), expected);
}

// @spec CFG-003
#[test]
fn without_a_home_directory_the_settings_file_is_relative_to_the_working_directory() {
    let expected = PathBuf::from("./botsignal/settings.toml");

    assert_eq!(resolve_config_path(None, None::<&Path>), expected);
    assert_eq!(resolve_config_path(Some(""), None::<&Path>), expected);
}

// ---------------------------------------------------------------------------
// Test settings loading - missing file returns default terminal
// ---------------------------------------------------------------------------

// @spec CFG-008,CFG-006
#[test]
fn load_settings_missing_file_returns_default() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");

    let settings = load_settings(&path);
    assert_eq!(
        settings.terminal, "Terminal",
        "missing config file should yield default terminal 'Terminal'"
    );
}

// @spec CFG-014
#[test]
fn get_terminal_app_returns_default_when_no_config_and_no_env() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");

    let app = get_terminal_app(&path, None);
    assert_eq!(
        app, "Terminal",
        "with no config file and no env override, terminal should default to 'Terminal'"
    );
}

// ---------------------------------------------------------------------------
// Test settings loading - valid config file returns configured terminal
// ---------------------------------------------------------------------------

// @spec CFG-005
#[test]
fn load_settings_valid_config_returns_configured_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"terminal = \"Ghostty\"\n")
        .expect("failed to write config");
    drop(file);

    let settings = load_settings(&path);
    assert_eq!(
        settings.terminal, "Ghostty",
        "config with terminal = 'Ghostty' should return 'Ghostty'"
    );
}

// @spec CFG-014
#[test]
fn get_terminal_app_reads_from_config_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"terminal = \"Ghostty\"\n")
        .expect("failed to write config");
    drop(file);

    let app = get_terminal_app(&path, None);
    assert_eq!(
        app, "Ghostty",
        "get_terminal_app should return 'Ghostty' from config file"
    );
}

// ---------------------------------------------------------------------------
// Test settings loading - env var overrides config file
// ---------------------------------------------------------------------------

// @spec CFG-014,CFG-015
#[test]
fn get_terminal_app_env_var_overrides_config_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"terminal = \"Ghostty\"\n")
        .expect("failed to write config");
    drop(file);

    // Use env_override parameter instead of actual env var (thread-safe)
    let app = get_terminal_app(&path, Some("iTerm2"));
    assert_eq!(
        app, "iTerm2",
        "env override should take precedence over config file value"
    );
}

// ---------------------------------------------------------------------------
// Test settings loading - malformed config file logs warning and
//           returns default
// ---------------------------------------------------------------------------

// @spec CFG-010
#[test]
fn load_settings_malformed_config_returns_default() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"this is not valid toml [][[]")
        .expect("failed to write config");
    drop(file);

    let settings = load_settings(&path);
    assert_eq!(
        settings.terminal, "Terminal",
        "malformed config file should fall back to default 'Terminal'"
    );
}

// @spec CFG-010,CFG-014
#[test]
fn get_terminal_app_malformed_config_returns_default() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    let mut file = std::fs::File::create(&path).expect("failed to create temp config file");
    file.write_all(b"{{invalid toml}}")
        .expect("failed to write config");
    drop(file);

    let app = get_terminal_app(&path, None);
    assert_eq!(
        app, "Terminal",
        "malformed config should fall back to default 'Terminal'"
    );
}

// ---------------------------------------------------------------------------
// Test notify route passes pane_id and terminal_app to platform
// ---------------------------------------------------------------------------

struct RecordingPlatform {
    calls: Arc<Mutex<Vec<RecordedCall>>>,
}

#[derive(Debug, Clone)]
struct RecordedCall {
    title: String,
    subtitle: Option<String>,
    message: String,
    pane_id: Option<String>,
    terminal_app: String,
}

impl RecordingPlatform {
    fn new() -> (Self, Arc<Mutex<Vec<RecordedCall>>>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        (
            RecordingPlatform {
                calls: calls.clone(),
            },
            calls,
        )
    }
}

impl Platform for RecordingPlatform {
    fn check_prerequisites(&self) {}

    fn send_notification(
        &self,
        title: &str,
        subtitle: Option<&str>,
        message: &str,
        _session_id: &str,
        pane_id: Option<&str>,
        terminal_app: &str,
        _sound: Option<&str>,
        _state: &str,
    ) {
        let mut calls = self.calls.lock().unwrap();
        calls.push(RecordedCall {
            title: title.to_string(),
            subtitle: subtitle.map(|s| s.to_string()),
            message: message.to_string(),
            pane_id: pane_id.map(|s| s.to_string()),
            terminal_app: terminal_app.to_string(),
        });
    }

    fn run_poll_loop(&self) {}

    fn dismiss_notification(&self, _session_id: &str) {}

    fn has_pending_notification(&self, _session_id: &str, _state: &str) -> bool {
        false
    }

    fn navigate_to_pane(&self, _app_name: &str, _pane_id: &str) -> Result<(), std::io::Error> {
        Ok(())
    }

    fn should_suppress_notification(&self, _tmux_pane: Option<&str>, _terminal_app: &str) -> bool {
        false
    }
}

async fn start_recording_server() -> (String, Arc<Mutex<Vec<RecordedCall>>>) {
    let (platform, calls) = RecordingPlatform::new();
    let mut state_inner = State::with_platform(platform);
    state_inner
        .sessions
        .insert("abc123".into(), common::session("abc123"));
    let state: AppState = Arc::new(Mutex::new(state_inner));
    let app = botsignal::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{addr}"), calls)
}

// @spec NOTIF-014
#[tokio::test]
async fn notify_passes_pane_id_and_terminal_app_to_platform() {
    let (base, calls) = start_recording_server().await;
    let client = reqwest::Client::new();

    let resp = client
        .post(format!("{base}/notify"))
        .json(&NotifyRequest {
            session_id: "abc123".into(),
            message: "Claude needs permission".into(),
            title: "Permission needed".into(),
            notification_type: Some("permission_prompt".into()),
            tmux_pane: Some("%42".into()),
        })
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let recorded = calls.lock().unwrap();
    assert_eq!(recorded.len(), 1, "platform should have been called once");

    let call = &recorded[0];
    assert_eq!(call.title, "Permission needed");
    assert_eq!(call.message, "Claude needs permission");
    // subtitle is None in tests because tmux context resolution requires real tmux
    assert!(call.subtitle.is_none());
    assert_eq!(
        call.pane_id.as_deref(),
        Some("%42"),
        "platform should receive the pane_id from the request"
    );
    assert!(
        !call.terminal_app.is_empty(),
        "platform should receive a non-empty terminal_app"
    );
}

// @spec NOTIF-009,CFG-006
#[tokio::test]
async fn notify_without_pane_passes_none_pane_id_to_platform() {
    let (base, calls) = start_recording_server().await;
    let client = reqwest::Client::new();

    let resp = client
        .post(format!("{base}/notify"))
        .json(&NotifyRequest {
            session_id: "abc123".into(),
            message: "Task complete".into(),
            title: "Done".into(),
            notification_type: Some("task_complete".into()),
            tmux_pane: None,
        })
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let recorded = calls.lock().unwrap();
    assert_eq!(recorded.len(), 1, "platform should have been called once");

    let call = &recorded[0];
    assert_eq!(
        call.pane_id, None,
        "platform should receive None pane_id when no tmux_pane in request"
    );
    assert_eq!(
        call.terminal_app, "Terminal",
        "platform should default to 'Terminal' when no config is set"
    );
}

// @spec CFG-005
#[test]
fn settings_accept_a_branch_pattern_and_leave_it_uninterpreted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, "branch_pattern = 'not ( valid'\n").unwrap();
    assert_eq!(
        load_settings(&path).branch_pattern.as_deref(),
        Some("not ( valid")
    );
    assert_eq!(Settings::default().branch_pattern, None);
}
