// Integration tests for focused-pane notification suppression via the Platform trait.
//
// After the Platform refactor, suppression is handled by platform.should_suppress_notification()
// and the route calls platform.send_notification() only when not suppressed.

use botsignal::models::{AppState, NotifyRequest, Session, State};
use botsignal::platform::Platform;
use std::sync::{Arc, Mutex};

// ---------------------------------------------------------------------------
// SuppressingMockPlatform — always suppresses notifications
// ---------------------------------------------------------------------------

struct SuppressingMockPlatform {
    send_count: Arc<Mutex<usize>>,
}

impl SuppressingMockPlatform {
    fn new() -> (Self, Arc<Mutex<usize>>) {
        let count = Arc::new(Mutex::new(0));
        (SuppressingMockPlatform { send_count: count.clone() }, count)
    }
}

impl Platform for SuppressingMockPlatform {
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
    ) {
        let mut count = self.send_count.lock().unwrap();
        *count += 1;
    }

    fn run_poll_loop(&self) {}

    fn navigate_to_pane(&self, _app_name: &str, _pane_id: &str) -> Result<(), std::io::Error> {
        Ok(())
    }

    fn should_suppress_notification(&self, _tmux_pane: Option<&str>, _terminal_app: &str) -> bool {
        true // always suppress
    }
}

// ---------------------------------------------------------------------------
// Server helpers
// ---------------------------------------------------------------------------

async fn start_server_with_suppressing_platform() -> (String, Arc<Mutex<usize>>) {
    let (platform, send_count) = SuppressingMockPlatform::new();
    let mut state_inner = State::with_platform(platform);
    state_inner.sessions.insert(
        "sess-focus".into(),
        Session {
            session_id: "sess-focus".into(),
            transcript_path: None,
            cwd: None,
            permission_mode: None,
            tmux_pane: Some("%42".into()),
            terminal_app: Some("Terminal".into()),
            current_state: Some("active".into()),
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
    (format!("http://{addr}"), send_count)
}

// ---------------------------------------------------------------------------
// POST /notify suppresses notification but updates session state
// ---------------------------------------------------------------------------

// @spec NOTIF-019,SESS-005
#[tokio::test]
async fn notify_suppresses_send_but_still_updates_state_when_pane_is_focused() {
    let (base, send_count) = start_server_with_suppressing_platform().await;
    let client = reqwest::Client::new();

    let resp = client
        .post(format!("{base}/notify"))
        .json(&NotifyRequest {
            session_id: "sess-focus".into(),
            message: "Claude has stopped".into(),
            title: "Idle".into(),
            notification_type: Some("stop".into()),
            tmux_pane: Some("%42".into()),
        })
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200, "POST /notify should return 200 even when suppressed");

    // platform.send_notification() should NOT have been called — it was suppressed.
    let count = *send_count.lock().unwrap();
    assert_eq!(
        count, 0,
        "platform.send_notification() should NOT be called when suppressed (got {count} calls)"
    );

    // Verify state was still updated to "idle" for notification_type "stop".
    let status_resp = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap();
    assert_eq!(status_resp.status(), 200);

    let body: serde_json::Value = status_resp.json().await.unwrap();
    let sessions = body["claudes"].as_array().unwrap();
    let session = sessions
        .iter()
        .find(|s| s["session_id"] == "sess-focus")
        .expect("sess-focus should still be in sessions list");

    assert_eq!(
        session["current_state"], "idle",
        "session state should have transitioned to 'idle' for notification_type 'stop', \
         even though the desktop notification was suppressed"
    );
}

// ---------------------------------------------------------------------------
// should_suppress returns false when terminal not frontmost (NoopPlatform)
// ---------------------------------------------------------------------------

// @spec PLAT-005
#[test]
fn should_suppress_returns_false_when_no_tmux_pane_and_terminal_not_frontmost() {
    let platform = botsignal::platform::NoopPlatform;
    let suppress = platform.should_suppress_notification(None, "Terminal");
    assert!(
        !suppress,
        "NoopPlatform::should_suppress_notification should return false"
    );
}
