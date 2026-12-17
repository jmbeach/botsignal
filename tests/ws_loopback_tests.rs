use std::sync::{Arc, Mutex};

use botsignal::models::{AppState, State};
// This import will fail until build_authenticated_router_with_bind_addr is implemented.
use botsignal::build_authenticated_router_with_bind_addr;
use tokio::net::TcpListener;

/// Helper: create a fresh AppState with no sessions.
fn empty_state() -> AppState {
    Arc::new(Mutex::new(State::with_platform(botsignal::platform::NoopPlatform)))
}

/// Helper: spawn an authenticated axum server with a specific bind address and return the base URL.
/// The bind_addr parameter controls the address the server reports for loopback checking
/// (the server always actually listens on 127.0.0.1 for test purposes).
async fn spawn_server_with_bind_addr(
    state: AppState,
    api_key: &str,
    bind_addr: &str,
) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{}", addr);

    let router = build_authenticated_router_with_bind_addr(
        state,
        api_key.to_string(),
        bind_addr.parse().expect("valid bind address"),
    );
    let handle = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });

    (base_url, handle)
}

// ---------------------------------------------------------------------------
// Scenario: Non-loopback bind address rejected
// WHEN a client sends a WebSocket upgrade request to GET /ws
//   AND the daemon is bound to a non-loopback address (e.g., 0.0.0.0)
// THEN the server SHALL respond with HTTP 403 Forbidden
//   AND a JSON error body explaining that WebSocket is only available on loopback
// ---------------------------------------------------------------------------
// @spec WS-011
#[tokio::test]
async fn ws_rejected_on_non_loopback_bind_address() {
    let state = empty_state();
    let (base_url, _handle) =
        spawn_server_with_bind_addr(state, "test-key-1234", "0.0.0.0").await;

    let client = reqwest::Client::new();
    let resp = client
        .get(format!("{}/ws?token=test-key-1234", base_url))
        .send()
        .await
        .expect("request should complete");

    assert_eq!(
        resp.status(),
        403,
        "WebSocket endpoint should return 403 when bound to non-loopback address"
    );

    let body: serde_json::Value = resp.json().await.unwrap();
    assert!(
        body["error"]
            .as_str()
            .unwrap_or("")
            .contains("loopback"),
        "Error message should mention loopback restriction, got: {}",
        body
    );
}

// ---------------------------------------------------------------------------
// Scenario: Loopback bind address allowed
// WHEN a client sends a WebSocket upgrade request to GET /ws?token=<valid_key>
//   AND the daemon is bound to a loopback address (127.0.0.1)
// THEN the server SHALL accept the upgrade and establish a WebSocket connection
// ---------------------------------------------------------------------------
// @spec WS-010,WS-013,WS-015
#[tokio::test]
async fn ws_allowed_on_loopback_bind_address() {
    let state = empty_state();
    let (base_url, _handle) =
        spawn_server_with_bind_addr(state, "test-key-1234", "127.0.0.1").await;

    // Convert http:// URL to ws:// for the WebSocket client
    let ws_url = base_url.replace("http://", "ws://");
    let ws_url = format!("{}/ws?token=test-key-1234", ws_url);

    // Attempt a WebSocket upgrade — this should succeed on loopback
    let (ws_stream, _response) = tokio_tungstenite::connect_async(&ws_url)
        .await
        .expect("WebSocket upgrade should succeed on loopback bind address");

    // Verify the connection is open by checking we can receive the initial snapshot
    use futures_util::StreamExt;
    let (_write, mut read) = ws_stream.split();

    // The server should send an initial snapshot message after connection
    let msg = tokio::time::timeout(std::time::Duration::from_secs(5), read.next())
        .await
        .expect("should receive a message within timeout")
        .expect("stream should not be empty")
        .expect("message should be valid");

    // Verify the initial snapshot message structure
    let text = msg.to_text().expect("message should be text");
    let parsed: serde_json::Value =
        serde_json::from_str(text).expect("message should be valid JSON");
    assert_eq!(
        parsed["event"], "snapshot",
        "First message should be a snapshot event"
    );
}
