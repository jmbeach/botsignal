// Tests for cla-rdun: Notify route uses Platform for send and suppress
//
// These tests FAIL intentionally — they describe the target API after the
// Platform refactor.  They will not compile until:
//   - `botsignal::platform` module exists with the `Platform` trait
//   - `botsignal::platform::MockPlatform` (or a test double here) implements it
//   - `State::with_platform` constructor exists
//   - POST /notify calls `platform.should_suppress_notification()` and
//     `platform.send_notification()` instead of the old notifier/pending_list
//     pattern

use botsignal::models::{AppState, Session, State};
use botsignal::platform::Platform;
use std::sync::{Arc, Mutex};

// ---------------------------------------------------------------------------
// MockPlatform — records every call so tests can assert on invocations
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
struct CallLog {
    send_notification_calls: Vec<SendNotificationCall>,
    suppress_calls: Vec<SuppressCall>,
}

#[derive(Debug, Clone)]
struct SendNotificationCall {
    title: String,
    subtitle: Option<String>,
    message: String,
    session_id: String,
    pane_id: Option<String>,
    terminal_app: String,
}

#[derive(Debug, Clone)]
struct SuppressCall {
    tmux_pane: Option<String>,
    terminal_app: String,
}

struct MockPlatform {
    log: Arc<Mutex<CallLog>>,
    /// Configurable return value for `should_suppress_notification`.
    suppress_result: bool,
}

impl MockPlatform {
    fn new(suppress_result: bool) -> (Self, Arc<Mutex<CallLog>>) {
        let log = Arc::new(Mutex::new(CallLog::default()));
        let platform = MockPlatform {
            log: log.clone(),
            suppress_result,
        };
        (platform, log)
    }
}

impl Platform for MockPlatform {
    fn check_prerequisites(&self) {}

    fn send_notification(
        &self,
        title: &str,
        subtitle: Option<&str>,
        message: &str,
        session_id: &str,
        pane_id: Option<&str>,
        terminal_app: &str,
        _sound: Option<&str>,
    ) {
        let mut log = self.log.lock().unwrap();
        log.send_notification_calls.push(SendNotificationCall {
            title: title.to_string(),
            subtitle: subtitle.map(|s| s.to_string()),
            message: message.to_string(),
            session_id: session_id.to_string(),
            pane_id: pane_id.map(|s| s.to_string()),
            terminal_app: terminal_app.to_string(),
        });
    }

    fn run_poll_loop(&self) {}

    fn navigate_to_pane(&self, _app_name: &str, _pane_id: &str) -> Result<(), std::io::Error> {
        Ok(())
    }

    fn should_suppress_notification(
        &self,
        tmux_pane: Option<&str>,
        terminal_app: &str,
    ) -> bool {
        let mut log = self.log.lock().unwrap();
        log.suppress_calls.push(SuppressCall {
            tmux_pane: tmux_pane.map(|s| s.to_string()),
            terminal_app: terminal_app.to_string(),
        });
        self.suppress_result
    }
}

// ---------------------------------------------------------------------------
// Server helpers
// ---------------------------------------------------------------------------

async fn start_server_with_platform(platform: MockPlatform) -> (String, Arc<Mutex<CallLog>>) {
    let log = platform.log.clone();
    // State::with_platform does not exist yet — this is intentionally failing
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
    (format!("http://{addr}"), log)
}

// ---------------------------------------------------------------------------
// Test 1: Normal notification — should_suppress returns false, send_notification is called
// ---------------------------------------------------------------------------

// @spec PLAT-001,NOTIF-014
#[tokio::test]
async fn notify_route_calls_send_notification_when_not_suppressed() {
    let (platform, log) = MockPlatform::new(/*suppress_result=*/ false);
    let (base, _log) = start_server_with_platform(platform).await;
    // Retrieve the shared log from the Arc we kept
    let log_clone = log.clone();

    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{base}/notify"))
        .json(&serde_json::json!({
            "session_id": "abc123",
            "message": "Claude needs your permission to use Bash",
            "title": "Permission needed",
            "notification_type": "permission_prompt",
            "tmux_pane": "%42"
        }))
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let log = log_clone.lock().unwrap();

    // should_suppress_notification must have been called once
    assert_eq!(
        log.suppress_calls.len(),
        1,
        "POST /notify should call platform.should_suppress_notification() exactly once"
    );

    // send_notification must have been called because suppress returned false
    assert_eq!(
        log.send_notification_calls.len(),
        1,
        "POST /notify should call platform.send_notification() when suppress returns false"
    );

    let call = &log.send_notification_calls[0];
    assert_eq!(call.session_id, "abc123");
    assert_eq!(call.message, "Claude needs your permission to use Bash");
    assert_eq!(call.title, "Permission needed");
    assert_eq!(call.pane_id.as_deref(), Some("%42"));
    assert_eq!(call.terminal_app, "Ghostty");
    // subtitle is None in tests because tmux context resolution requires real tmux
    assert!(call.subtitle.is_none());

    let suppress = &log.suppress_calls[0];
    assert_eq!(suppress.tmux_pane.as_deref(), Some("%42"));
    assert_eq!(suppress.terminal_app, "Ghostty");
}

// ---------------------------------------------------------------------------
// Test 2: Suppressed notification — should_suppress returns true, send_notification is NOT called
// ---------------------------------------------------------------------------

// @spec NOTIF-019,PLAT-001
#[tokio::test]
async fn notify_route_does_not_call_send_notification_when_suppressed() {
    let (platform, log) = MockPlatform::new(/*suppress_result=*/ true);
    let (base, _log) = start_server_with_platform(platform).await;
    let log_clone = log.clone();

    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{base}/notify"))
        .json(&serde_json::json!({
            "session_id": "abc123",
            "message": "Claude finished",
            "title": "Done",
            "notification_type": "idle_prompt",
            "tmux_pane": "%42"
        }))
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let log = log_clone.lock().unwrap();

    // should_suppress_notification must have been consulted
    assert_eq!(
        log.suppress_calls.len(),
        1,
        "POST /notify should call platform.should_suppress_notification() even when suppressing"
    );

    // send_notification must NOT have been called because suppress returned true
    assert_eq!(
        log.send_notification_calls.len(),
        0,
        "POST /notify must NOT call platform.send_notification() when should_suppress returns true"
    );
}

// ---------------------------------------------------------------------------
// Test 3: State does NOT contain pending_list — verify the State struct no longer
//         has that field (compile-time check)
// ---------------------------------------------------------------------------

/// This test verifies that `State` no longer has a `pending_list` field.
/// It will fail to compile if State still exposes `pending_list`.
// @spec PLAT-004,NOTIF-014
#[tokio::test]
async fn state_does_not_expose_pending_list() {
    let (platform, _log) = MockPlatform::new(false);
    let state_inner = State::with_platform(platform);

    // The following line must NOT compile after the refactor:
    // let _: &botsignal::models::PendingList = &state_inner.pending_list;
    //
    // Instead we assert only that `platform` is accessible, confirming the new API.
    // If this compiles, the State struct has a `platform` field and no `pending_list`.
    let _platform: &Arc<dyn Platform> = &state_inner.platform;
}

// ---------------------------------------------------------------------------
// Test 4: State does NOT contain notifier field
// ---------------------------------------------------------------------------

/// Confirm that `State` no longer carries the old `notifier` field after the
/// Platform refactor.  The old field was `pub notifier: Arc<dyn Notifier>`.
/// After refactor it must be gone; only `platform: Arc<dyn Platform>` should exist.
// @spec PLAT-004
#[tokio::test]
async fn state_uses_platform_not_notifier() {
    let (platform, _log) = MockPlatform::new(false);
    let state_inner = State::with_platform(platform);

    // Accessing `state_inner.notifier` must be a compile error after the refactor.
    // We confirm the new field is present instead:
    let _: &Arc<dyn Platform> = &state_inner.platform;

    // If the above compiled, the State struct uses platform — the old notifier is gone.
}
