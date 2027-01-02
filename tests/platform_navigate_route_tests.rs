// Tests for cla-43v8: Navigate route uses Platform.navigate_to_pane
//
// These tests FAIL intentionally — they describe the target API after the
// Platform refactor.  They will not compile until:
//   - `botsignal::platform` module exists with the `Platform` trait
//   - `State::with_platform` constructor exists
//   - POST /navigate calls `platform.navigate_to_pane(app_name, pane_id)`
//     instead of the old `activate_terminal` + `focus_tmux_pane` pattern

mod common;

use botsignal::models::{AppState, Session, State};
use botsignal::platform::Platform;
use std::sync::{Arc, Mutex};

// ---------------------------------------------------------------------------
// MockPlatform — records navigate_to_pane calls and returns a configurable result
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
struct CallLog {
    navigate_calls: Vec<NavigateCall>,
    send_notification_calls: usize,
    suppress_calls: usize,
}

#[derive(Debug, Clone, PartialEq)]
struct NavigateCall {
    app_name: String,
    pane_id: String,
}

struct MockPlatform {
    log: Arc<Mutex<CallLog>>,
    /// When Some(err), `navigate_to_pane` returns that error.
    navigate_error: Option<String>,
}

impl MockPlatform {
    fn new_succeeding() -> (Self, Arc<Mutex<CallLog>>) {
        let log = Arc::new(Mutex::new(CallLog::default()));
        let platform = MockPlatform {
            log: log.clone(),
            navigate_error: None,
        };
        (platform, log)
    }

    fn new_failing(error: &str) -> Self {
        MockPlatform {
            log: Arc::default(),
            navigate_error: Some(error.to_string()),
        }
    }
}

/// Collects everything logged through a subscriber writing to it.
#[derive(Clone, Default)]
struct LogCapture(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for LogCapture {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Platform for MockPlatform {
    fn check_prerequisites(&self) {}

    fn send_notification(
        &self,
        _title: &str,
        _subtitle: Option<&str>,
        _message: &str,
        _session_id: &str,
        _pane_id: Option<&str>,
        _terminal_app: &str,
        _sound: Option<&str>,
        _state: &str,
    ) {
        let mut log = self.log.lock().unwrap();
        log.send_notification_calls += 1;
    }

    fn run_poll_loop(&self) {}

    fn dismiss_notification(&self, _session_id: &str) {}

    fn has_pending_notification(&self, _session_id: &str, _state: &str) -> bool {
        false
    }

    fn navigate_to_pane(&self, app_name: &str, pane_id: &str) -> Result<(), std::io::Error> {
        let mut log = self.log.lock().unwrap();
        log.navigate_calls.push(NavigateCall {
            app_name: app_name.to_string(),
            pane_id: pane_id.to_string(),
        });
        match &self.navigate_error {
            None => Ok(()),
            Some(msg) => Err(std::io::Error::other(msg.clone())),
        }
    }

    fn should_suppress_notification(&self, _tmux_pane: Option<&str>, _terminal_app: &str) -> bool {
        let mut log = self.log.lock().unwrap();
        log.suppress_calls += 1;
        false
    }
}

// ---------------------------------------------------------------------------
// Server helpers
// ---------------------------------------------------------------------------

async fn make_state_with_tmux_session(platform: MockPlatform) -> AppState {
    // State::with_platform does not exist yet — intentionally failing
    let mut state_inner = State::with_platform(platform);
    state_inner.sessions.insert(
        "abc123".into(),
        Session {
            tmux_pane: Some("%42".into()),
            terminal_app: Some("Ghostty".into()),
            ..common::session("abc123")
        },
    );
    Arc::new(Mutex::new(state_inner))
}

async fn make_state_with_no_pane_session(platform: MockPlatform) -> AppState {
    let mut state_inner = State::with_platform(platform);
    state_inner.sessions.insert(
        "no-pane-session".into(),
        Session {
            tmux_pane: None, // No tmux pane
            terminal_app: Some("Ghostty".into()),
            ..common::session("no-pane-session")
        },
    );
    Arc::new(Mutex::new(state_inner))
}

async fn start_server(state: AppState) -> String {
    let app = botsignal::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

// ---------------------------------------------------------------------------
// Test 1: Successful navigation — navigate_to_pane called with correct args
// ---------------------------------------------------------------------------

// @spec REG-029,PLAT-001
#[tokio::test]
async fn navigate_route_calls_platform_navigate_to_pane_with_correct_args() {
    let (platform, log) = MockPlatform::new_succeeding();
    let log_clone = log.clone();
    let state = make_state_with_tmux_session(platform).await;
    let base = start_server(state).await;

    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{base}/navigate"))
        .json(&serde_json::json!({"session_id": "abc123"}))
        .send()
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        200,
        "POST /navigate should return 200 for a valid session with a tmux pane"
    );

    let log = log_clone.lock().unwrap();

    assert_eq!(
        log.navigate_calls.len(),
        1,
        "POST /navigate should call platform.navigate_to_pane() exactly once"
    );

    let call = &log.navigate_calls[0];
    assert_eq!(
        call.app_name, "Ghostty",
        "navigate_to_pane should receive the session's terminal_app"
    );
    assert_eq!(
        call.pane_id, "%42",
        "navigate_to_pane should receive the session's tmux_pane"
    );
}

// ---------------------------------------------------------------------------
// A navigation the platform tried and failed
// ---------------------------------------------------------------------------

// @spec REG-050
#[tokio::test]
async fn a_failed_navigation_answers_500_with_the_platforms_reason_and_logs_it() {
    let log = LogCapture::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_max_level(tracing::Level::WARN)
        .with_writer(move || writer.clone())
        .finish();
    // The server runs on this thread too, so its log lines are captured.
    let _guard = tracing::subscriber::set_default(subscriber);

    let reason = "tmux [\"switch-client\"] failed";
    let state = make_state_with_tmux_session(MockPlatform::new_failing(reason)).await;
    let base = start_server(state).await;

    let resp = reqwest::Client::new()
        .post(format!("{base}/navigate"))
        .json(&serde_json::json!({"session_id": "abc123"}))
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 500);
    assert_eq!(
        resp.json::<serde_json::Value>().await.unwrap(),
        serde_json::json!({ "error": reason })
    );
    let logged = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(logged.contains("WARN"), "logged: {logged}");
    assert!(logged.contains(reason), "logged: {logged}");
}

// ---------------------------------------------------------------------------
// Test 2: Session not found — returns 404, navigate_to_pane NOT called
// ---------------------------------------------------------------------------

// @spec REG-030
#[tokio::test]
async fn navigate_route_returns_404_for_unknown_session_and_does_not_call_platform() {
    let (platform, log) = MockPlatform::new_succeeding();
    let log_clone = log.clone();
    // Empty state — no sessions registered
    let state_inner = State::with_platform(platform);
    let state: AppState = Arc::new(Mutex::new(state_inner));
    let base = start_server(state).await;

    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{base}/navigate"))
        .json(&serde_json::json!({"session_id": "nonexistent-session"}))
        .send()
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        404,
        "POST /navigate should return 404 for an unknown session"
    );

    let log = log_clone.lock().unwrap();

    assert_eq!(
        log.navigate_calls.len(),
        0,
        "platform.navigate_to_pane() must NOT be called when the session does not exist"
    );
}

// ---------------------------------------------------------------------------
// Test 3: Session without tmux pane — returns 422, navigate_to_pane NOT called
// ---------------------------------------------------------------------------

// @spec REG-031
#[tokio::test]
async fn navigate_route_returns_422_for_session_without_tmux_pane_and_does_not_call_platform() {
    let (platform, log) = MockPlatform::new_succeeding();
    let log_clone = log.clone();
    let state = make_state_with_no_pane_session(platform).await;
    let base = start_server(state).await;

    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{base}/navigate"))
        .json(&serde_json::json!({"session_id": "no-pane-session"}))
        .send()
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        422,
        "POST /navigate should return 422 when the session has no tmux pane"
    );

    let log = log_clone.lock().unwrap();

    assert_eq!(
        log.navigate_calls.len(),
        0,
        "platform.navigate_to_pane() must NOT be called when the session has no tmux pane"
    );
}

// ---------------------------------------------------------------------------
// Test 4: navigate_to_pane receives the terminal app from State.terminal_app
//         when session.terminal_app is None (fallback to global default)
// ---------------------------------------------------------------------------

// @spec REG-029
#[tokio::test]
async fn navigate_route_falls_back_to_state_terminal_app_when_session_has_none() {
    let (platform, log) = MockPlatform::new_succeeding();
    let log_clone = log.clone();

    // Build state with a session that has no terminal_app set
    let mut state_inner = State::with_platform(platform);
    state_inner.terminal_app = "Alacritty".to_string();
    state_inner.sessions.insert(
        "no-terminal-session".into(),
        Session {
            tmux_pane: Some("%7".into()),
            terminal_app: None, // No per-session terminal_app — must fall back to State.terminal_app
            ..common::session("no-terminal-session")
        },
    );
    let state: AppState = Arc::new(Mutex::new(state_inner));
    let base = start_server(state).await;

    let client = reqwest::Client::new();
    let resp = client
        .post(format!("{base}/navigate"))
        .json(&serde_json::json!({"session_id": "no-terminal-session"}))
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let log = log_clone.lock().unwrap();
    assert_eq!(log.navigate_calls.len(), 1);

    let call = &log.navigate_calls[0];
    assert_eq!(
        call.app_name, "Alacritty",
        "navigate_to_pane should use State.terminal_app when session.terminal_app is None"
    );
    assert_eq!(call.pane_id, "%7");
}
