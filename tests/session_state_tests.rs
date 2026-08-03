use botsignal::models::{
    AppState, NotifyRequest, Session, SessionAddRequest, State, StatusResponse,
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

/// Test that session-add sets current_state to active
// @spec SESS-003
#[tokio::test]
async fn session_add_sets_current_state_to_active() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    client
        .post(format!("{base}/session-add"))
        .json(&SessionAddRequest {
            session_id: "state-test-1".into(),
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

    assert_eq!(status.claudes.len(), 1);
    let session = &status.claudes[0];
    assert_eq!(session.session_id, "state-test-1");
    assert_eq!(
        session.current_state.as_deref(),
        Some("active"),
        "session added via /session-add should have current_state = active"
    );
}

/// Test that discovered session has null current_state
// @spec SESS-002
#[tokio::test]
async fn discovered_session_has_null_current_state() {
    // A session inserted directly into state (as process discovery would do)
    // should have current_state = None (null).
    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
    state_inner.sessions.insert(
        "discovered-1".into(),
        Session {
            session_id: "discovered-1".into(),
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
    let state: AppState = Arc::new(Mutex::new(state_inner));
    let app = botsignal::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let base = format!("http://{addr}");
    let client = reqwest::Client::new();

    let status: StatusResponse = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    assert_eq!(status.claudes.len(), 1);
    let session = &status.claudes[0];
    assert_eq!(session.session_id, "discovered-1");
    assert!(
        session.current_state.is_none(),
        "discovered session should have current_state = null, got: {:?}",
        session.current_state
    );
}

/// Test that status response includes current_state field
// @spec REG-002,SESS-002
#[tokio::test]
async fn status_response_includes_current_state_field() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    client
        .post(format!("{base}/session-add"))
        .json(&SessionAddRequest {
            session_id: "state-field-test".into(),
            transcript_path: None,
            cwd: None,
            permission_mode: None,
            tmux_pane: None,
            terminal_app: None,
        })
        .send()
        .await
        .unwrap();

    // Check raw JSON to verify current_state key is present
    let body: serde_json::Value = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let claudes = body["claudes"].as_array().expect("claudes should be an array");
    assert_eq!(claudes.len(), 1);
    let session_json = &claudes[0];
    assert!(
        session_json.get("current_state").is_some(),
        "status response session object must include 'current_state' key, got: {session_json}"
    );
}

/// Test that stop notification sets state to idle
// @spec SESS-005
#[tokio::test]
async fn stop_notification_sets_state_to_idle() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    // First add a session (which should set state to active)
    client
        .post(format!("{base}/session-add"))
        .json(&SessionAddRequest {
            session_id: "stop-test".into(),
            transcript_path: None,
            cwd: None,
            permission_mode: None,
            tmux_pane: None,
            terminal_app: None,
        })
        .send()
        .await
        .unwrap();

    // Send a stop notification
    let resp = client
        .post(format!("{base}/notify"))
        .json(&NotifyRequest {
            session_id: "stop-test".into(),
            message: "Claude stopped".into(),
            title: "Stopped".into(),
            notification_type: Some("stop".into()),
            tmux_pane: None,
        })
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);

    // Verify state changed to idle
    let status: StatusResponse = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let session = status
        .claudes
        .iter()
        .find(|s| s.session_id == "stop-test")
        .expect("session should still exist after stop notification");
    assert_eq!(
        session.current_state.as_deref(),
        Some("idle"),
        "session state should be idle after stop notification"
    );
}
