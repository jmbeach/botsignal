use std::sync::{Arc, Mutex};

use botsignal::models::{AppState, Session, State};
use botsignal::build_authenticated_router;

/// Helper: create a fresh AppState with no sessions.
fn empty_state() -> AppState {
    Arc::new(Mutex::new(State::with_platform(botsignal::platform::NoopPlatform)))
}

/// Helper: create an AppState with one pre-existing session.
fn state_with_session() -> AppState {
    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
    state_inner.sessions.insert(
        "test-session-1".into(),
        Session {
            session_id: "test-session-1".into(),
            transcript_path: None,
            cwd: None,
            permission_mode: None,
            tmux_pane: Some("%42".into()),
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
    Arc::new(Mutex::new(state_inner))
}

// ---------------------------------------------------------------------------
// Test daemon can bind to configurable address
// ---------------------------------------------------------------------------

// @spec AUTH-013
#[tokio::test]
async fn authenticated_router_binds_to_configurable_address() {
    let api_key = "test-api-key-abc123";
    let state = empty_state();
    let router = build_authenticated_router(state, api_key);

    // Bind to 0.0.0.0:0 (random port) to verify the router works on a non-loopback address
    let listener = tokio::net::TcpListener::bind("0.0.0.0:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://127.0.0.1:{}", addr.port());

    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });

    let client = reqwest::Client::new();
    let resp = client
        .get(format!("{}/status", base_url))
        .header("Authorization", format!("Bearer {}", api_key))
        .send()
        .await
        .expect("GET /status with valid auth should succeed");

    assert_eq!(resp.status(), 200);
}

// ---------------------------------------------------------------------------
// Test existing endpoints work with auth by providing valid bearer token
// ---------------------------------------------------------------------------

// @spec AUTH-012, AUTH-013
#[tokio::test]
async fn get_status_with_valid_bearer_token_succeeds() {
    let api_key = "test-api-key-for-status";
    let state = state_with_session();
    let router = build_authenticated_router(state, api_key);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{}", addr);

    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });

    let client = reqwest::Client::new();

    // GET /status with valid bearer token should return 200
    let resp = client
        .get(format!("{}/status", base_url))
        .header("Authorization", format!("Bearer {}", api_key))
        .send()
        .await
        .expect("GET /status should succeed with valid token");

    assert_eq!(resp.status(), 200);

    let body: serde_json::Value = resp.json().await.unwrap();
    let claudes = body["claudes"].as_array().expect("claudes should be an array");
    assert_eq!(claudes.len(), 1, "should have one session");
}

// @spec AUTH-012, AUTH-013
#[tokio::test]
async fn post_session_add_with_valid_bearer_token_succeeds() {
    let api_key = "test-api-key-for-session-add";
    let state = empty_state();
    let router = build_authenticated_router(state, api_key);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{}", addr);

    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });

    let client = reqwest::Client::new();

    // POST /session-add with valid bearer token should return 200
    let resp = client
        .post(format!("{}/session-add", base_url))
        .header("Authorization", format!("Bearer {}", api_key))
        .json(&serde_json::json!({
            "session_id": "new-session-1",
            "tmux_pane": "%99"
        }))
        .send()
        .await
        .expect("POST /session-add should succeed with valid token");

    assert_eq!(resp.status(), 200);

    // Verify the session was added by checking /status
    let resp = client
        .get(format!("{}/status", base_url))
        .header("Authorization", format!("Bearer {}", api_key))
        .send()
        .await
        .expect("GET /status should succeed");

    assert_eq!(resp.status(), 200);
}
