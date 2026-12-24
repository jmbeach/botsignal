use std::sync::{Arc, Mutex};

use botsignal::build_authenticated_router;
use botsignal::models::{AppState, State};
use futures_util::StreamExt;
use tokio::net::TcpListener;

/// Helper: create a fresh AppState with no sessions.
fn empty_state() -> AppState {
    Arc::new(Mutex::new(State::with_platform(
        botsignal::platform::NoopPlatform,
    )))
}

/// Helper: spawn an authenticated axum server on a random port and return the base URL.
async fn spawn_authenticated_server(
    state: AppState,
    api_key: String,
) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{}", addr);

    let router = build_authenticated_router(state, api_key);
    let handle = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });

    (base_url, handle)
}

// ---------------------------------------------------------------------------
// cla-td11: WS upgrade rejected without token → assert 401
// WHEN a client sends a request to GET /ws without a token query parameter
// THEN the server responds with HTTP 401 Unauthorized
// ---------------------------------------------------------------------------
// @spec WS-012
#[tokio::test]
async fn ws_upgrade_rejected_without_token() {
    let state = empty_state();
    let (base_url, _handle) =
        spawn_authenticated_server(state, "test-ws-key-1234".to_string()).await;

    let client = reqwest::Client::new();
    let resp = client
        .get(format!("{}/ws", base_url))
        .send()
        .await
        .expect("request should complete");

    assert_eq!(
        resp.status(),
        401,
        "GET /ws without token should return 401, got {}",
        resp.status()
    );
}

// ---------------------------------------------------------------------------
// cla-w0p4: WS upgrade rejected with invalid token → assert 401
// WHEN a client sends a request to GET /ws?token=<invalid>
// THEN the server responds with HTTP 401 Unauthorized
// ---------------------------------------------------------------------------
// @spec WS-012
#[tokio::test]
async fn ws_upgrade_rejected_with_invalid_token() {
    let state = empty_state();
    let (base_url, _handle) =
        spawn_authenticated_server(state, "test-ws-key-1234".to_string()).await;

    let client = reqwest::Client::new();
    let resp = client
        .get(format!("{}/ws?token=wrong-key", base_url))
        .send()
        .await
        .expect("request should complete");

    assert_eq!(
        resp.status(),
        401,
        "GET /ws with invalid token should return 401, got {}",
        resp.status()
    );
}

// ---------------------------------------------------------------------------
// cla-hrx1: WS upgrade succeeds with valid token on loopback
// WHEN a client sends a WebSocket upgrade request to ws://.../ws?token=<valid>
//   and the daemon is bound to a loopback address
// THEN the connection is upgraded
// AND the first message received is a JSON snapshot event
// ---------------------------------------------------------------------------
// @spec WS-010,WS-013,WS-015, WS-014
#[tokio::test]
async fn ws_upgrade_succeeds_with_valid_token_on_loopback() {
    let state = empty_state();
    let (base_url, _handle) =
        spawn_authenticated_server(state, "test-ws-key-1234".to_string()).await;

    // Convert http:// URL to ws:// URL for WebSocket connection
    let ws_url = base_url.replace("http://", "ws://");
    let ws_url = format!("{}/ws?token=test-ws-key-1234", ws_url);

    // Attempt WebSocket connection — should succeed on loopback with valid token
    let (mut ws_stream, _response) = tokio_tungstenite::connect_async(&ws_url)
        .await
        .expect("WebSocket connection should succeed with valid token on loopback");

    // The first message should be a snapshot event with the current state
    let msg = ws_stream
        .next()
        .await
        .expect("should receive at least one message")
        .expect("message should not be an error");

    let text = msg.to_text().expect("first message should be a text frame");
    let json: serde_json::Value =
        serde_json::from_str(text).expect("first message should be valid JSON");

    assert_eq!(
        json["event"], "snapshot",
        "first WebSocket message should be a snapshot event, got: {}",
        json
    );
    assert!(
        json["data"]["claudes"].is_array(),
        "snapshot data should contain a claudes array, got: {}",
        json
    );
}
