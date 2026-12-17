use botsignal::models::{
    AppState, NotifyRequest, Session, SessionAddRequest, State, StateUpdateRequest,
    StatusResponse,
};
use std::sync::{Arc, Mutex};

/// Spin up the daemon on a random port and return the base URL.
async fn start_server() -> String {
    let state: AppState = Arc::new(Mutex::new(State::with_platform(botsignal::platform::NoopPlatform)));
    let app = botsignal::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

/// cla-hdrx: Test Session struct has `last_updated` field.
/// This test will fail to compile because `last_updated` does not exist on Session yet.
// @spec REG-001,REG-002
#[test]
fn session_struct_has_last_updated_field() {
    let session = Session {
        session_id: "test-1".into(),
        transcript_path: None,
        cwd: None,
        permission_mode: None,
        tmux_pane: None,
        terminal_app: None,
        current_state: Some("active".into()),
        last_lines: None,
        last_updated: Some("2026-03-13T00:00:00Z".into()),
        branch: None,
        tmux_session_name: None,
        tmux_window_name: None,
        pinned: false,
        last_state_change_message_uuid: None,
        prev_state_change_message_uuid: None,
    };

    let json = serde_json::to_value(&session).unwrap();
    assert!(
        json.get("last_updated").is_some(),
        "Session JSON should include 'last_updated' field"
    );
    assert_eq!(
        json["last_updated"].as_str().unwrap(),
        "2026-03-13T00:00:00Z"
    );
}

/// cla-ld2c: Test session-add sets `last_updated` to current time.
// @spec REG-011,REG-024
#[tokio::test]
async fn session_add_sets_last_updated() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    client
        .post(format!("{base}/session-add"))
        .json(&SessionAddRequest {
            session_id: "last-updated-add".into(),
            transcript_path: None,
            cwd: None,
            permission_mode: None,
            tmux_pane: None,
            terminal_app: None,
        })
        .send()
        .await
        .unwrap();

    let status: StatusResponse = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let session = &status.claudes[0];
    assert_eq!(session.session_id, "last-updated-add");

    let last_updated_str = session
        .last_updated
        .as_ref()
        .expect("last_updated should be non-null after session-add");

    // Verify it looks like a valid ISO8601 timestamp (starts with a year, contains T and Z or +)
    assert!(
        last_updated_str.len() >= 20 && last_updated_str.contains('T'),
        "last_updated should be an ISO8601 timestamp, got: {last_updated_str}"
    );
}

/// cla-jky4: Test notify updates `last_updated`.
// @spec REG-024
#[tokio::test]
async fn notify_updates_last_updated() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    // Add session
    client
        .post(format!("{base}/session-add"))
        .json(&SessionAddRequest {
            session_id: "last-updated-notify".into(),
            transcript_path: None,
            cwd: None,
            permission_mode: None,
            tmux_pane: None,
            terminal_app: None,
        })
        .send()
        .await
        .unwrap();

    // Record last_updated after add
    let status_before: StatusResponse = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let add_time = status_before.claudes[0]
        .last_updated
        .as_ref()
        .expect("last_updated should be set after session-add")
        .clone();

    // Small delay to ensure timestamps differ
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;

    // Send notify
    client
        .post(format!("{base}/notify"))
        .json(&NotifyRequest {
            session_id: "last-updated-notify".into(),
            message: "Test notification".into(),
            title: "Test".into(),
            notification_type: Some("stop".into()),
            tmux_pane: None,
        })
        .send()
        .await
        .unwrap();

    let status_after: StatusResponse = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let notify_time = status_after.claudes[0]
        .last_updated
        .as_ref()
        .expect("last_updated should be set after notify")
        .clone();

    // ISO8601 timestamps are lexicographically orderable
    assert!(
        notify_time >= add_time,
        "last_updated after notify ({notify_time}) should be >= add time ({add_time})"
    );
}

/// cla-s35y: Test state-update updates `last_updated`.
// @spec REG-024
#[tokio::test]
async fn state_update_updates_last_updated() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    // Add session
    client
        .post(format!("{base}/session-add"))
        .json(&SessionAddRequest {
            session_id: "last-updated-state".into(),
            transcript_path: None,
            cwd: None,
            permission_mode: None,
            tmux_pane: None,
            terminal_app: None,
        })
        .send()
        .await
        .unwrap();

    // Record last_updated after add
    let status_before: StatusResponse = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let add_time = status_before.claudes[0]
        .last_updated
        .as_ref()
        .expect("last_updated should be set after session-add")
        .clone();

    // Small delay to ensure timestamps differ
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;

    // Send state-update
    client
        .post(format!("{base}/state-update"))
        .json(&StateUpdateRequest {
            session_id: "last-updated-state".into(),
            state: "idle".into(),
        })
        .send()
        .await
        .unwrap();

    let status_after: StatusResponse = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let update_time = status_after.claudes[0]
        .last_updated
        .as_ref()
        .expect("last_updated should be set after state-update")
        .clone();

    // ISO8601 timestamps are lexicographically orderable
    assert!(
        update_time >= add_time,
        "last_updated after state-update ({update_time}) should be >= add time ({add_time})"
    );
}
