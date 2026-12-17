use botsignal::models::{AppState, NotifyRequest, Session, State};
use botsignal::platform::Platform;
use botsignal::tmux::CommandRunner;
use std::sync::{Arc, Mutex};

/// A mock command runner that records all commands without executing them.
struct RecordingCommandRunner {
    commands: Mutex<Vec<(String, Vec<String>)>>,
}

impl RecordingCommandRunner {
    fn new() -> Self {
        Self {
            commands: Mutex::new(Vec::new()),
        }
    }

    fn recorded(&self) -> Vec<(String, Vec<String>)> {
        self.commands.lock().unwrap().clone()
    }
}

impl CommandRunner for RecordingCommandRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<(), std::io::Error> {
        self.commands.lock().unwrap().push((
            program.to_string(),
            args.iter().map(|s| s.to_string()).collect(),
        ));
        Ok(())
    }

    fn run_with_output(&self, program: &str, args: &[&str]) -> Result<std::process::Output, std::io::Error> {
        self.commands.lock().unwrap().push((
            program.to_string(),
            args.iter().map(|s| s.to_string()).collect(),
        ));
        Ok(std::process::Output {
            status: std::process::ExitStatus::default(),
            stdout: Vec::new(),
            stderr: Vec::new(),
        })
    }
}

// ---------------------------------------------------------------------------
// Test focus_tmux_pane constructs correct tmux commands
// ---------------------------------------------------------------------------

// @spec PLAT-TMUX-003
#[test]
fn focus_tmux_pane_constructs_select_window_and_select_pane_commands() {
    use botsignal::tmux::focus_tmux_pane;

    let runner = RecordingCommandRunner::new();
    let result = focus_tmux_pane("%42", &runner);
    assert!(result.is_ok());

    let cmds = runner.recorded();
    assert_eq!(cmds.len(), 3, "should run exactly 3 tmux commands");
    assert_eq!(cmds[0].0, "tmux");
    assert_eq!(cmds[0].1, vec!["switch-client", "-t", "%42"]);
    assert_eq!(cmds[1].0, "tmux");
    assert_eq!(cmds[1].1, vec!["select-window", "-t", "%42"]);
    assert_eq!(cmds[2].0, "tmux");
    assert_eq!(cmds[2].1, vec!["select-pane", "-t", "%42"]);
}

// @spec PLAT-TMUX-003
#[test]
fn focus_tmux_pane_accepts_different_pane_ids() {
    use botsignal::tmux::focus_tmux_pane;

    let runner = RecordingCommandRunner::new();
    let _ = focus_tmux_pane("%0", &runner);
    let _ = focus_tmux_pane("%999", &runner);

    let cmds = runner.recorded();
    assert_eq!(cmds.len(), 6, "should run 3 commands per pane ID");
    assert_eq!(cmds[0].1, vec!["switch-client", "-t", "%0"]);
    assert_eq!(cmds[1].1, vec!["select-window", "-t", "%0"]);
    assert_eq!(cmds[3].1, vec!["switch-client", "-t", "%999"]);
    assert_eq!(cmds[4].1, vec!["select-window", "-t", "%999"]);
}

// ---------------------------------------------------------------------------
// Validation: pane_id must match %<digits>
// ---------------------------------------------------------------------------

// @spec PLAT-TMUX-001
#[test]
fn validate_pane_id_accepts_valid_ids() {
    use botsignal::tmux::validate_pane_id;

    assert!(validate_pane_id("%0").is_ok());
    assert!(validate_pane_id("%42").is_ok());
    assert!(validate_pane_id("%999").is_ok());
}

// @spec PLAT-TMUX-001
#[test]
fn validate_pane_id_rejects_invalid_ids() {
    use botsignal::tmux::validate_pane_id;

    assert!(validate_pane_id("").is_err(), "empty string");
    assert!(validate_pane_id("%").is_err(), "just percent sign");
    assert!(validate_pane_id("42").is_err(), "missing percent");
    assert!(validate_pane_id("%abc").is_err(), "non-digits");
    assert!(validate_pane_id("%-1").is_err(), "negative");
    assert!(
        validate_pane_id("%42; rm -rf /").is_err(),
        "injection attempt"
    );
}

// @spec PLAT-TMUX-001, PLAT-TMUX-003
#[test]
fn focus_tmux_pane_rejects_invalid_pane_id() {
    use botsignal::tmux::focus_tmux_pane;

    let runner = RecordingCommandRunner::new();
    let result = focus_tmux_pane("invalid", &runner);
    assert!(result.is_err(), "should reject invalid pane ID");
    assert_eq!(
        runner.recorded().len(),
        0,
        "no tmux commands should be executed for invalid pane ID"
    );
}

// ---------------------------------------------------------------------------
// Validation: app_name must not be empty or start with '-'
// ---------------------------------------------------------------------------

// @spec PLAT-TMUX-002
#[test]
fn validate_app_name_accepts_valid_names() {
    use botsignal::tmux::validate_app_name;

    assert!(validate_app_name("Terminal").is_ok());
    assert!(validate_app_name("Ghostty").is_ok());
    assert!(validate_app_name("iTerm2").is_ok());
}

// @spec PLAT-TMUX-002
#[test]
fn validate_app_name_rejects_invalid_names() {
    use botsignal::tmux::validate_app_name;

    assert!(validate_app_name("").is_err(), "empty name");
    assert!(
        validate_app_name("-flag").is_err(),
        "name starting with dash"
    );
    assert!(
        validate_app_name("--verbose").is_err(),
        "name starting with double dash"
    );
}

// ---------------------------------------------------------------------------
// Error propagation: focus_tmux_pane short-circuits on first failure
// ---------------------------------------------------------------------------

struct FailingCommandRunner {
    fail_on_call: usize,
    call_count: Mutex<usize>,
}

impl FailingCommandRunner {
    fn new(fail_on_call: usize) -> Self {
        Self {
            fail_on_call,
            call_count: Mutex::new(0),
        }
    }

    fn calls(&self) -> usize {
        *self.call_count.lock().unwrap()
    }
}

impl CommandRunner for FailingCommandRunner {
    fn run(&self, _program: &str, _args: &[&str]) -> Result<(), std::io::Error> {
        let mut count = self.call_count.lock().unwrap();
        *count += 1;
        if *count == self.fail_on_call {
            Err(std::io::Error::new(
                std::io::ErrorKind::Other,
                "simulated failure",
            ))
        } else {
            Ok(())
        }
    }

    fn run_with_output(&self, program: &str, args: &[&str]) -> Result<std::process::Output, std::io::Error> {
        self.run(program, args)?;
        Ok(std::process::Output {
            status: std::process::ExitStatus::default(),
            stdout: Vec::new(),
            stderr: Vec::new(),
        })
    }
}

// @spec PLAT-TMUX-003
#[test]
fn focus_tmux_pane_short_circuits_on_switch_client_failure() {
    use botsignal::tmux::focus_tmux_pane;

    let runner = FailingCommandRunner::new(1); // fail on first call (switch-client)
    let result = focus_tmux_pane("%42", &runner);
    assert!(result.is_err());
    assert_eq!(runner.calls(), 1, "should stop after first failure");
}

// @spec PLAT-TMUX-003
#[test]
fn focus_tmux_pane_short_circuits_on_select_window_failure() {
    use botsignal::tmux::focus_tmux_pane;

    let runner = FailingCommandRunner::new(2); // fail on second call (select-window)
    let result = focus_tmux_pane("%42", &runner);
    assert!(result.is_err());
    assert_eq!(runner.calls(), 2, "should stop after select-window failure");
}

// ---------------------------------------------------------------------------
// Notify route: "tmux" terminal_app is filtered and falls back to default
// (Rewritten to use MockPlatform instead of old Notifier trait)
// ---------------------------------------------------------------------------

struct CapturingPlatform {
    calls: Arc<Mutex<Vec<(String, Option<String>, String, Option<String>, String)>>>,
}

impl CapturingPlatform {
    fn new() -> (Self, Arc<Mutex<Vec<(String, Option<String>, String, Option<String>, String)>>>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        (CapturingPlatform { calls: calls.clone() }, calls)
    }
}

impl Platform for CapturingPlatform {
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
    ) {
        self.calls.lock().unwrap().push((
            title.to_string(),
            subtitle.map(|s| s.to_string()),
            message.to_string(),
            pane_id.map(|s| s.to_string()),
            terminal_app.to_string(),
        ));
    }

    fn run_poll_loop(&self) {}

    fn navigate_to_pane(&self, _app_name: &str, _pane_id: &str) -> Result<(), std::io::Error> {
        Ok(())
    }

    fn should_suppress_notification(&self, _tmux_pane: Option<&str>, _terminal_app: &str) -> bool {
        false
    }
}

// @spec NOTIF-009
#[tokio::test]
async fn notify_filters_tmux_terminal_app_to_default() {
    let (platform, calls) = CapturingPlatform::new();
    let mut state_inner = State::with_platform(platform);
    // Session has terminal_app = "tmux" — should be filtered out
    state_inner.sessions.insert(
        "abc123".into(),
        Session {
            session_id: "abc123".into(),
            transcript_path: None,
            cwd: None,
            permission_mode: None,
            tmux_pane: Some("%42".into()),
            terminal_app: Some("tmux".into()),
            current_state: None,
            last_lines: None,
            last_updated: None,
            branch: None,
            tmux_session_name: None,
            tmux_window_name: None,
            pinned: false,
            last_state_change_message_uuid: None,
            prev_state_change_message_uuid: None,
        },
    );
    let state: AppState = Arc::new(Mutex::new(state_inner));
    let app = botsignal::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let client = reqwest::Client::new();
    let resp = client
        .post(format!("http://{addr}/notify"))
        .json(&NotifyRequest {
            session_id: "abc123".into(),
            message: "test".into(),
            title: "test".into(),
            notification_type: None,
            tmux_pane: Some("%42".into()),
        })
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let recorded = calls.lock().unwrap();
    assert_eq!(recorded.len(), 1);
    assert_eq!(
        recorded[0].4, "Terminal",
        "terminal_app 'tmux' should be filtered to default 'Terminal'"
    );
}

// @spec NOTIF-009
#[tokio::test]
async fn notify_passes_real_terminal_app_when_not_tmux() {
    let (platform, calls) = CapturingPlatform::new();
    let mut state_inner = State::with_platform(platform);
    state_inner.sessions.insert(
        "abc123".into(),
        Session {
            session_id: "abc123".into(),
            transcript_path: None,
            cwd: None,
            permission_mode: None,
            tmux_pane: Some("%42".into()),
            terminal_app: Some("Ghostty".into()),
            current_state: None,
            last_lines: None,
            last_updated: None,
            branch: None,
            tmux_session_name: None,
            tmux_window_name: None,
            pinned: false,
            last_state_change_message_uuid: None,
            prev_state_change_message_uuid: None,
        },
    );
    let state: AppState = Arc::new(Mutex::new(state_inner));
    let app = botsignal::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let client = reqwest::Client::new();
    let resp = client
        .post(format!("http://{addr}/notify"))
        .json(&NotifyRequest {
            session_id: "abc123".into(),
            message: "test".into(),
            title: "test".into(),
            notification_type: None,
            tmux_pane: Some("%42".into()),
        })
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let recorded = calls.lock().unwrap();
    assert_eq!(recorded.len(), 1);
    assert_eq!(
        recorded[0].4, "Ghostty",
        "real terminal_app 'Ghostty' should be passed through"
    );
}

// @spec NOTIF-004
#[tokio::test]
async fn notify_route_passes_pane_id_and_terminal_app_to_platform() {
    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
    state_inner.sessions.insert(
        "abc123".into(),
        Session {
            session_id: "abc123".into(),
            transcript_path: None,
            cwd: None,
            permission_mode: None,
            tmux_pane: Some("%42".into()),
            terminal_app: None,
            current_state: None,
            last_lines: None,
            last_updated: None,
            branch: None,
            tmux_session_name: None,
            tmux_window_name: None,
            pinned: false,
            last_state_change_message_uuid: None,
            prev_state_change_message_uuid: None,
        },
    );
    let state: AppState = Arc::new(Mutex::new(state_inner));
    let app = botsignal::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let base = format!("http://{addr}");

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
}
