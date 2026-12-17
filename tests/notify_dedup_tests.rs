// Tests for notification dedup behavior.
//
// After the Platform refactor, dedup is internal to Platform::send_notification().
// The route simply calls platform.send_notification() — dedup is not visible at
// the route level. These tests verify that send_notification is called for each
// POST /notify and that the platform receives the correct session_id.

use botsignal::models::{AppState, NotifyRequest, Session, State};
use botsignal::platform::Platform;
use std::sync::{Arc, Mutex};

// ---------------------------------------------------------------------------
// TrackingPlatform — records all send_notification calls
// ---------------------------------------------------------------------------

struct TrackingPlatform {
    calls: Arc<Mutex<Vec<String>>>,
}

impl TrackingPlatform {
    fn new() -> (Self, Arc<Mutex<Vec<String>>>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        (TrackingPlatform { calls: calls.clone() }, calls)
    }
}

impl Platform for TrackingPlatform {
    fn check_prerequisites(&self) {}

    fn send_notification(
        &self,
        _title: &str,
        _subtitle: Option<&str>,
        _message: &str,
        session_id: &str,
        _pane_id: Option<&str>,
        _terminal_app: &str,
        _sound: Option<&str>,
    ) {
        let mut calls = self.calls.lock().unwrap();
        calls.push(session_id.to_string());
    }

    fn run_poll_loop(&self) {}

    fn navigate_to_pane(&self, _app_name: &str, _pane_id: &str) -> Result<(), std::io::Error> {
        Ok(())
    }

    fn should_suppress_notification(&self, _tmux_pane: Option<&str>, _terminal_app: &str) -> bool {
        false
    }
}

async fn start_server_with_tracking(
    sessions: Vec<&str>,
) -> (String, Arc<Mutex<Vec<String>>>) {
    let (platform, calls) = TrackingPlatform::new();
    let mut state_inner = State::with_platform(platform);
    for sid in sessions {
        state_inner.sessions.insert(
            sid.into(),
            Session {
                session_id: sid.into(),
                transcript_path: None,
                cwd: None,
                permission_mode: None,
                tmux_pane: None,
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
    }
    let state: AppState = Arc::new(Mutex::new(state_inner));
    let app = botsignal::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{addr}"), calls)
}

/// Test that second notification for same session calls send_notification again.
/// Dedup (dismissing the old notification) is now internal to the platform.
// @spec NOTIF-014
#[tokio::test]
async fn second_notification_calls_send_notification_for_same_session() {
    let (base, calls) = start_server_with_tracking(vec!["sess-1"]).await;
    let client = reqwest::Client::new();

    // First notification
    let resp = client
        .post(format!("{base}/notify"))
        .json(&NotifyRequest {
            session_id: "sess-1".into(),
            message: "First notification".into(),
            title: "Permission needed".into(),
            notification_type: Some("permission_prompt".into()),
            tmux_pane: Some("%1".into()),
        })
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);

    // Second notification for the SAME session
    let resp = client
        .post(format!("{base}/notify"))
        .json(&NotifyRequest {
            session_id: "sess-1".into(),
            message: "Second notification".into(),
            title: "Permission needed again".into(),
            notification_type: Some("permission_prompt".into()),
            tmux_pane: Some("%1".into()),
        })
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);

    // send_notification should have been called twice (once per /notify request)
    let logged = calls.lock().unwrap();
    assert_eq!(
        logged.len(), 2,
        "Expected 2 send_notification calls (one per POST /notify), got {}",
        logged.len()
    );
    assert_eq!(logged[0], "sess-1");
    assert_eq!(logged[1], "sess-1");
}

/// Test that rapid successive notifications all call send_notification.
// @spec NOTIF-014
#[tokio::test]
async fn rapid_successive_notifications_all_call_send_notification() {
    let (base, calls) = start_server_with_tracking(vec!["sess-1"]).await;
    let client = reqwest::Client::new();

    let messages = ["First message", "Second message", "Third message"];

    for msg in &messages {
        let resp = client
            .post(format!("{base}/notify"))
            .json(&NotifyRequest {
                session_id: "sess-1".into(),
                message: msg.to_string(),
                title: "Notification".into(),
                notification_type: Some("permission_prompt".into()),
                tmux_pane: Some("%1".into()),
            })
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200, "POST /notify should return 200 for message: {msg}");
    }

    // All 3 should have called send_notification
    let logged = calls.lock().unwrap();
    assert_eq!(
        logged.len(), 3,
        "Expected 3 send_notification calls, got {}",
        logged.len()
    );
}
