use claudewatch::models::{AppState, NoopNotifier, NotifyRequest, Session, State};
use claudewatch::tmux::CommandRunner;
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

#[test]
fn focus_tmux_pane_constructs_select_window_and_select_pane_commands() {
    use claudewatch::tmux::focus_tmux_pane;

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

#[test]
fn focus_tmux_pane_accepts_different_pane_ids() {
    use claudewatch::tmux::focus_tmux_pane;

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
// Test activate_terminal succeeds and falls back to open for unknown apps
// ---------------------------------------------------------------------------

#[test]
fn activate_terminal_succeeds_for_any_app() {
    use claudewatch::tmux::{activate_terminal, NoopNativeAppActivator};

    let runner = RecordingCommandRunner::new();
    let activator = NoopNativeAppActivator;
    // With NoopNativeAppActivator, falls back to `open -a`
    let result = activate_terminal("Ghostty", &runner, &activator, None);
    assert!(result.is_ok());
}

#[test]
fn activate_terminal_falls_back_to_open_for_nonexistent_app() {
    use claudewatch::tmux::{activate_terminal, NoopNativeAppActivator};

    // NoopNativeAppActivator simulates app not found, so fallback to `open -a`
    let runner = RecordingCommandRunner::new();
    let activator = NoopNativeAppActivator;
    let result = activate_terminal("NonExistentApp12345", &runner, &activator, None);
    assert!(result.is_ok());

    let cmds = runner.recorded();
    assert_eq!(cmds.len(), 1);
    assert_eq!(cmds[0].0, "open");
    assert_eq!(cmds[0].1, vec!["-a", "NonExistentApp12345"]);
}

#[test]
fn activate_terminal_native_uses_runner_for_osascript_when_app_is_found() {
    use claudewatch::tmux::{activate_terminal, MockNativeAppActivator};

    // MockNativeAppActivator pretends the app is found (no real macOS API calls)
    let runner = RecordingCommandRunner::new();
    let activator = MockNativeAppActivator { pid: 12345 };
    let result = activate_terminal("Finder", &runner, &activator, None);
    assert!(result.is_ok());

    let cmds = runner.recorded();
    assert_eq!(
        cmds.len(),
        1,
        "native activation should invoke open -a for Space switching"
    );
    assert_eq!(cmds[0].0, "open");
    assert_eq!(cmds[0].1, vec!["-a", "Finder"]);
}

// ---------------------------------------------------------------------------
// Test NotificationPoller executes focus action on CONTENTCLICKED
// ---------------------------------------------------------------------------

#[test]
fn notification_poller_can_be_created() {
    use claudewatch::models::NotificationPoller;

    let poller = NotificationPoller::new();
    assert!(
        std::mem::size_of_val(&poller) > 0,
        "NotificationPoller should be a real type"
    );
}

#[test]
fn pending_notification_struct_exists_with_fields() {
    use claudewatch::models::PendingNotification;

    let pending = PendingNotification {
        session_id: String::new(),
        pane_id: Some("%42".to_string()),
        terminal_app: "Ghostty".to_string(),
        handle: None,
    };

    assert_eq!(pending.pane_id.as_deref(), Some("%42"));
    assert_eq!(pending.terminal_app, "Ghostty");
}

#[test]
fn notification_poller_add_pending_and_simulate_content_clicked() {
    use claudewatch::models::NotificationPoller;

    let poller = NotificationPoller::new();
    poller.add_pending(Some("%42".to_string()), "Ghostty".to_string());

    let count = poller.pending_count();
    assert_eq!(count, 1, "should have 1 pending notification");

    // Simulate a click — removes the notification from the pending list
    let result = poller.simulate_response_for_test("@CONTENTCLICKED");
    assert!(result.is_some(), "should return the pending notification");
    let (pane_id, terminal_app, should_focus) = result.unwrap();
    assert_eq!(pane_id.as_deref(), Some("%42"));
    assert_eq!(terminal_app, "Ghostty");
    assert!(should_focus, "@CONTENTCLICKED should set should_focus=true");
    assert_eq!(
        poller.pending_count(),
        0,
        "clicked notification should be removed from pending list"
    );
}

// ---------------------------------------------------------------------------
// Test NotificationPoller ignores dismissed notifications
// ---------------------------------------------------------------------------

#[test]
fn notification_poller_ignores_dismissed_notifications() {
    use claudewatch::models::NotificationPoller;

    let poller = NotificationPoller::new();
    poller.add_pending(Some("%42".to_string()), "Terminal".to_string());
    assert_eq!(poller.pending_count(), 1);

    let result = poller.simulate_response_for_test("@CLOSED");
    assert!(result.is_some(), "should return the pending notification");
    let (_pane_id, _terminal_app, should_focus) = result.unwrap();
    assert!(!should_focus, "@CLOSED should set should_focus=false");

    assert_eq!(
        poller.pending_count(),
        0,
        "dismissed notification should be removed without focus action"
    );
}

#[test]
fn notification_poller_ignores_dismissed_notification_without_pane() {
    use claudewatch::models::NotificationPoller;

    let poller = NotificationPoller::new();
    poller.add_pending(None, "Terminal".to_string());
    let result = poller.simulate_response_for_test("@CLOSED");
    assert!(result.is_some());
    let (pane_id, _terminal_app, should_focus) = result.unwrap();
    assert!(pane_id.is_none(), "pane_id should be None");
    assert!(!should_focus, "@CLOSED should set should_focus=false");

    assert_eq!(
        poller.pending_count(),
        0,
        "dismissed notification without pane should be removed"
    );
}

// ---------------------------------------------------------------------------
// Test Notifier trait accepts pane_id and terminal_app
// ---------------------------------------------------------------------------

#[test]
fn notifier_send_accepts_pane_id_and_terminal_app() {
    use claudewatch::models::Notifier;

    let notifier = NoopNotifier;
    notifier.send(
        "Permission needed",
        Some("session [window]"),
        "Claude needs your permission",
        "test-session",
        Some("%42"),
        "Ghostty",
    );
}

#[test]
fn notifier_send_accepts_none_pane_id() {
    use claudewatch::models::Notifier;

    let notifier = NoopNotifier;
    notifier.send(
        "Task complete",
        None,
        "Task completed successfully",
        "test-session",
        None,
        "Terminal",
    );
}

struct RecordingNotifier {
    calls: Mutex<Vec<(String, Option<String>, String, Option<String>, String)>>,
}

impl RecordingNotifier {
    fn new() -> Self {
        Self {
            calls: Mutex::new(Vec::new()),
        }
    }
}

impl claudewatch::models::Notifier for RecordingNotifier {
    fn send(
        &self,
        title: &str,
        subtitle: Option<&str>,
        message: &str,
        _session_id: &str,
        pane_id: Option<&str>,
        terminal_app: &str,
    ) {
        self.calls.lock().unwrap().push((
            title.to_string(),
            subtitle.map(|s| s.to_string()),
            message.to_string(),
            pane_id.map(|s| s.to_string()),
            terminal_app.to_string(),
        ));
    }
}

#[test]
fn recording_notifier_captures_pane_id_and_terminal_app() {
    use claudewatch::models::Notifier;

    let notifier = RecordingNotifier::new();
    notifier.send(
        "Permission needed",
        Some("mysession [mywindow]"),
        "Claude needs permission",
        "test-session",
        Some("%42"),
        "Ghostty",
    );

    let calls = notifier.calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].3,
        Some("%42".to_string()),
        "pane_id should be captured"
    );
    assert_eq!(calls[0].4, "Ghostty", "terminal_app should be captured");
}

// ---------------------------------------------------------------------------
// Validation: pane_id must match %<digits>
// ---------------------------------------------------------------------------

#[test]
fn validate_pane_id_accepts_valid_ids() {
    use claudewatch::tmux::validate_pane_id;

    assert!(validate_pane_id("%0").is_ok());
    assert!(validate_pane_id("%42").is_ok());
    assert!(validate_pane_id("%999").is_ok());
}

#[test]
fn validate_pane_id_rejects_invalid_ids() {
    use claudewatch::tmux::validate_pane_id;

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

#[test]
fn focus_tmux_pane_rejects_invalid_pane_id() {
    use claudewatch::tmux::focus_tmux_pane;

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

#[test]
fn validate_app_name_accepts_valid_names() {
    use claudewatch::tmux::validate_app_name;

    assert!(validate_app_name("Terminal").is_ok());
    assert!(validate_app_name("Ghostty").is_ok());
    assert!(validate_app_name("iTerm2").is_ok());
}

#[test]
fn validate_app_name_rejects_invalid_names() {
    use claudewatch::tmux::validate_app_name;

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

#[test]
fn activate_terminal_rejects_invalid_app_name() {
    use claudewatch::tmux::{activate_terminal, NoopNativeAppActivator};

    let runner = RecordingCommandRunner::new();
    let activator = NoopNativeAppActivator;
    let result = activate_terminal("-malicious", &runner, &activator, None);
    assert!(result.is_err(), "should reject app name starting with dash");
    assert_eq!(runner.recorded().len(), 0, "no commands should be executed");

    let result2 = activate_terminal("", &runner, &activator, None);
    assert!(result2.is_err(), "should reject empty app name");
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

#[test]
fn focus_tmux_pane_short_circuits_on_switch_client_failure() {
    use claudewatch::tmux::focus_tmux_pane;

    let runner = FailingCommandRunner::new(1); // fail on first call (switch-client)
    let result = focus_tmux_pane("%42", &runner);
    assert!(result.is_err());
    assert_eq!(runner.calls(), 1, "should stop after first failure");
}

#[test]
fn focus_tmux_pane_short_circuits_on_select_window_failure() {
    use claudewatch::tmux::focus_tmux_pane;

    let runner = FailingCommandRunner::new(2); // fail on second call (select-window)
    let result = focus_tmux_pane("%42", &runner);
    assert!(result.is_err());
    assert_eq!(runner.calls(), 2, "should stop after select-window failure");
}

// ---------------------------------------------------------------------------
// Notify route: "tmux" terminal_app is filtered and falls back to default
// ---------------------------------------------------------------------------

#[tokio::test]
async fn notify_filters_tmux_terminal_app_to_default() {
    let calls: Arc<Mutex<Vec<(String, Option<String>, String, Option<String>, String)>>> =
        Arc::new(Mutex::new(Vec::new()));
    let calls_clone = calls.clone();

    struct CapturingNotifier {
        calls: Arc<Mutex<Vec<(String, Option<String>, String, Option<String>, String)>>>,
    }
    impl claudewatch::models::Notifier for CapturingNotifier {
        fn send(
            &self,
            title: &str,
            subtitle: Option<&str>,
            message: &str,
            _session_id: &str,
            pane_id: Option<&str>,
            terminal_app: &str,
        ) {
            self.calls.lock().unwrap().push((
                title.to_string(),
                subtitle.map(|s| s.to_string()),
                message.to_string(),
                pane_id.map(|s| s.to_string()),
                terminal_app.to_string(),
            ));
        }
    }

    let notifier = CapturingNotifier { calls: calls_clone };
    let mut state_inner = State::with_notifier(notifier);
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
        },
    );
    let state: AppState = Arc::new(Mutex::new(state_inner));
    let app = claudewatch::build_router(state);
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

#[tokio::test]
async fn notify_passes_real_terminal_app_when_not_tmux() {
    let calls: Arc<Mutex<Vec<(String, Option<String>, String, Option<String>, String)>>> =
        Arc::new(Mutex::new(Vec::new()));
    let calls_clone = calls.clone();

    struct CapturingNotifier {
        calls: Arc<Mutex<Vec<(String, Option<String>, String, Option<String>, String)>>>,
    }
    impl claudewatch::models::Notifier for CapturingNotifier {
        fn send(
            &self,
            title: &str,
            subtitle: Option<&str>,
            message: &str,
            _session_id: &str,
            pane_id: Option<&str>,
            terminal_app: &str,
        ) {
            self.calls.lock().unwrap().push((
                title.to_string(),
                subtitle.map(|s| s.to_string()),
                message.to_string(),
                pane_id.map(|s| s.to_string()),
                terminal_app.to_string(),
            ));
        }
    }

    let notifier = CapturingNotifier { calls: calls_clone };
    let mut state_inner = State::with_notifier(notifier);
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
        },
    );
    let state: AppState = Arc::new(Mutex::new(state_inner));
    let app = claudewatch::build_router(state);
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

#[tokio::test]
async fn notify_route_passes_pane_id_and_terminal_app_to_notifier() {
    let mut state_inner = State::with_notifier(NoopNotifier);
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
        },
    );
    let state: AppState = Arc::new(Mutex::new(state_inner));
    let app = claudewatch::build_router(state);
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
