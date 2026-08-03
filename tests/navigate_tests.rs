use botsignal::models::{AppState, Session, State};
use std::sync::{Arc, Mutex};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Spin up an unauthenticated server with pre-populated state and return the base URL.
async fn start_server_with_state(state: AppState) -> String {
    let app = botsignal::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

/// Spin up an authenticated server with pre-populated state and return the base URL.
async fn start_authenticated_server_with_state(state: AppState, api_key: String) -> String {
    let app = botsignal::build_authenticated_router(state, api_key);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

// ---------------------------------------------------------------------------
// cla-17pk: POST /navigate returns 200 and focuses tmux pane for valid session
// ---------------------------------------------------------------------------

// @spec REG-029
#[tokio::test]
async fn navigate_returns_200_for_valid_session_with_tmux_pane() {
    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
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
    let base = start_server_with_state(state).await;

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
}

// ---------------------------------------------------------------------------
// cla-ub2q: POST /navigate returns 404 for unknown session
// ---------------------------------------------------------------------------

// @spec REG-030
#[tokio::test]
async fn navigate_returns_404_for_unknown_session() {
    let state: AppState = Arc::new(Mutex::new(State::with_platform(botsignal::platform::NoopPlatform)));
    let base = start_server_with_state(state).await;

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
}

// ---------------------------------------------------------------------------
// cla-vjct: POST /navigate returns 422 for session without tmux pane
// ---------------------------------------------------------------------------

// @spec REG-031
#[tokio::test]
async fn navigate_returns_422_for_session_without_tmux_pane() {
    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
    state_inner.sessions.insert(
        "no-pane-session".into(),
        Session {
            session_id: "no-pane-session".into(),
            transcript_path: None,
            cwd: None,
            permission_mode: None,
            tmux_pane: None,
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
    let base = start_server_with_state(state).await;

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
        "POST /navigate should return 422 for a session without a tmux pane"
    );
}

// ---------------------------------------------------------------------------
// cla-7ehs: POST /navigate returns 401 without auth
// ---------------------------------------------------------------------------

// @spec AUTH-012, AUTH-014
#[tokio::test]
async fn navigate_returns_401_without_auth_token() {
    let state: AppState = Arc::new(Mutex::new(State::with_platform(botsignal::platform::NoopPlatform)));
    let base =
        start_authenticated_server_with_state(state, "test-api-key-secret".to_string()).await;

    let client = reqwest::Client::new();
    // Send POST /navigate without any Authorization header
    let resp = client
        .post(format!("{base}/navigate"))
        .json(&serde_json::json!({"session_id": "abc123"}))
        .send()
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        401,
        "POST /navigate should return 401 when no auth token is provided"
    );
}
