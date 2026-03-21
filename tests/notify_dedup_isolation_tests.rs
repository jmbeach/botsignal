use claudewatch::models::{
    AppState, Notifier, NotifyRequest, PendingNotification, Session, State,
};
use std::sync::{Arc, Mutex};

/// A test notifier that records pending notifications with session_id into a shared
/// PendingList, mimicking what MacNotifier does but without sending real notifications.
/// This relies on PendingNotification gaining a `session_id: String` field (which
/// doesn't exist yet, causing a compilation failure — the TDD "red" step).
struct TrackingNotifier {
    pending: claudewatch::models::PendingList,
}

impl TrackingNotifier {
    fn new(pending: claudewatch::models::PendingList) -> Self {
        Self { pending }
    }
}

impl Notifier for TrackingNotifier {
    fn send(
        &self,
        _title: &str,
        _subtitle: Option<&str>,
        _message: &str,
        session_id: &str,
        pane_id: Option<&str>,
        terminal_app: &str,
    ) {
        let mut list = self.pending.lock().unwrap();
        list.push_back(PendingNotification {
            session_id: session_id.to_string(),
            pane_id: pane_id.map(|s| s.to_string()),
            terminal_app: terminal_app.to_string(),
            handle: None,
        });
    }
}

/// Helper: count how many pending notifications exist for a given session_id.
fn count_pending_for_session(
    pending: &claudewatch::models::PendingList,
    session_id: &str,
) -> usize {
    let list = pending.lock().unwrap();
    list.iter()
        .filter(|n| n.session_id == session_id)
        .count()
}

/// Spin up the daemon on a random port with pre-registered sessions and a
/// TrackingNotifier so we can inspect pending notifications after /notify calls.
async fn start_server_with_tracking(
    sessions: Vec<&str>,
) -> (String, claudewatch::models::PendingList) {
    let pending: claudewatch::models::PendingList =
        Arc::new(Mutex::new(std::collections::VecDeque::new()));
    let notifier = TrackingNotifier::new(pending.clone());

    let mut state_inner = State::with_notifier_and_pending(notifier, pending.clone());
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
            },
        );
    }
    let state: AppState = Arc::new(Mutex::new(state_inner));
    let app = claudewatch::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{addr}"), pending)
}

/// Test that first notification for a session with no existing pending
/// works normally — it should be added to the pending list without error.
#[tokio::test]
async fn first_notification_for_session_adds_to_pending_list() {
    let (base, pending) = start_server_with_tracking(vec!["abc"]).await;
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

    // After one notification for session "abc", the pending list should contain
    // exactly one entry with session_id "abc".
    assert_eq!(
        count_pending_for_session(&pending, "abc"),
        1,
        "Expected exactly 1 pending notification for session 'abc'"
    );
}

/// Test that notification for a different session is unaffected.
/// Send notification for session 'abc', then for session 'xyz'. Both should
/// remain in the pending list — dedup only removes duplicates for the *same* session.
#[tokio::test]
async fn notification_for_different_session_is_unaffected() {
    let (base, pending) = start_server_with_tracking(vec!["abc", "xyz"]).await;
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

    // Both sessions should have exactly 1 pending notification each.
    // Dedup should NOT remove notifications for different sessions.
    assert_eq!(
        count_pending_for_session(&pending, "abc"),
        1,
        "Expected 1 pending notification for session 'abc' (should not be affected by 'xyz')"
    );
    assert_eq!(
        count_pending_for_session(&pending, "xyz"),
        1,
        "Expected 1 pending notification for session 'xyz'"
    );

    // Total pending should be exactly 2
    let total = pending.lock().unwrap().len();
    assert_eq!(
        total, 2,
        "Expected 2 total pending notifications (one per session), got {total}"
    );
}
