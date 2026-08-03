// Tests for notification dedup isolation between sessions.
//
// After the Platform refactor, dedup is internal to Platform::send_notification().
// These tests verify that notifications for different sessions are both dispatched
// independently through the platform.

use botsignal::models::{AppState, NotifyRequest, Session, State};
use botsignal::platform::Platform;
use std::sync::{Arc, Mutex};

// ---------------------------------------------------------------------------
// TrackingPlatform — records send_notification calls with session_id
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

/// Test that first notification for a session calls send_notification.
// @spec NOTIF-014
#[tokio::test]
async fn first_notification_for_session_calls_send_notification() {
    let (base, calls) = start_server_with_tracking(vec!["abc"]).await;
    let client = reqwest::Client::new();

    let resp = client
        .post(format!("{base}/notify"))
        .json(&NotifyRequest {
            session_id: "abc".into(),
            message: "Claude needs permission".into(),
            title: "Permission needed".into(),
            notification_type: Some("permission_prompt".into()),
            tmux_pane: None,
        })
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let logged = calls.lock().unwrap();
    assert_eq!(
        logged.len(), 1,
        "Expected 1 send_notification call for session 'abc'"
    );
    assert_eq!(logged[0], "abc");
}

/// Test that notifications for different sessions both call send_notification.
// @spec NOTIF-013, NOTIF-014
#[tokio::test]
async fn notification_for_different_session_is_independent() {
    let (base, calls) = start_server_with_tracking(vec!["abc", "xyz"]).await;
    let client = reqwest::Client::new();

    // Send notification for session "abc"
    let resp1 = client
        .post(format!("{base}/notify"))
        .json(&NotifyRequest {
            session_id: "abc".into(),
            message: "Claude needs permission".into(),
            title: "Permission needed".into(),
            notification_type: Some("permission_prompt".into()),
            tmux_pane: None,
        })
        .send()
        .await
        .unwrap();
    assert_eq!(resp1.status(), 200);

    // Send notification for session "xyz"
    let resp2 = client
        .post(format!("{base}/notify"))
        .json(&NotifyRequest {
            session_id: "xyz".into(),
            message: "Task completed".into(),
            title: "Task complete".into(),
            notification_type: Some("task_complete".into()),
            tmux_pane: None,
        })
        .send()
        .await
        .unwrap();
    assert_eq!(resp2.status(), 200);

    // Both sessions should have send_notification called
    let logged = calls.lock().unwrap();
    assert_eq!(
        logged.len(), 2,
        "Expected 2 send_notification calls (one per session), got {}",
        logged.len()
    );
    assert!(logged.contains(&"abc".to_string()), "should have sent for 'abc'");
    assert!(logged.contains(&"xyz".to_string()), "should have sent for 'xyz'");
}
