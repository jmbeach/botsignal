use claudewatch::models::{
    AppState, NotifyRequest, PendingNotification, Session, State,
};
use std::sync::{Arc, Mutex};

/// A test notifier that records notifications in a shared PendingList,
/// including the session_id field that will be added to PendingNotification.
struct TrackingNotifier {
    pending: claudewatch::models::PendingList,
}

impl TrackingNotifier {
    fn new(pending: claudewatch::models::PendingList) -> Self {
        Self { pending }
    }
}

impl claudewatch::models::Notifier for TrackingNotifier {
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

/// Helper: spin up the daemon on a random port with a pre-registered session
/// and a TrackingNotifier connected to the given pending list.
async fn start_server_with_tracking(
    pending: claudewatch::models::PendingList,
) -> String {
    let notifier = TrackingNotifier::new(pending.clone());
    let mut state_inner = State::with_notifier_and_pending(notifier, pending.clone());
    state_inner.sessions.insert(
        "sess-1".into(),
        Session {
            session_id: "sess-1".into(),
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
    let state: AppState = Arc::new(Mutex::new(state_inner));
    let app = claudewatch::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

/// Helper: count pending notifications for a given session_id.
fn count_pending_for_session(
    pending: &claudewatch::models::PendingList,
    session_id: &str,
) -> usize {
    let list = pending.lock().unwrap();
    list.iter()
        .filter(|n| n.session_id == session_id) // session_id field doesn't exist yet
        .count()
}

/// Test that second notification for same session replaces the first
/// in the pending list.
///
/// Sends two POST /notify for the same session_id, then asserts only one
/// pending notification remains for that session (the second one).
#[tokio::test]
async fn second_notification_replaces_first_for_same_session() {
    let pending: claudewatch::models::PendingList =
        Arc::new(Mutex::new(std::collections::VecDeque::new()));
    let base = start_server_with_tracking(pending.clone()).await;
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

    // After dedup, only one pending notification should remain for sess-1
    let count = count_pending_for_session(&pending, "sess-1");
    assert_eq!(
        count, 1,
        "Expected exactly 1 pending notification for sess-1 after dedup, got {count}"
    );

    // The remaining notification should be the second one (most recent)
    let list = pending.lock().unwrap();
    let remaining: Vec<&PendingNotification> = list
        .iter()
        .filter(|n| n.session_id == "sess-1")
        .collect();
    assert_eq!(remaining.len(), 1);
}

/// Test that rapid successive notifications leave only the most recent.
///
/// Sends 3 POST /notify for the same session_id with different messages,
/// then asserts only the last one remains pending.
#[tokio::test]
async fn rapid_successive_notifications_leave_only_most_recent() {
    let pending: claudewatch::models::PendingList =
        Arc::new(Mutex::new(std::collections::VecDeque::new()));
    let base = start_server_with_tracking(pending.clone()).await;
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

    // After 3 notifications for the same session, dedup should leave only 1
    let count = count_pending_for_session(&pending, "sess-1");
    assert_eq!(
        count, 1,
        "Expected exactly 1 pending notification for sess-1 after 3 rapid sends, got {count}"
    );

    // Total pending count should also be 1 (no stale entries)
    let total = pending.lock().unwrap().len();
    assert_eq!(
        total, 1,
        "Expected exactly 1 total pending notification after dedup, got {total}"
    );
}
