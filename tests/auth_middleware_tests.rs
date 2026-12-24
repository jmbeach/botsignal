use std::sync::{Arc, Mutex};

use botsignal::build_authenticated_router;
use botsignal::models::{AppState, State};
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
// Scenario: Missing authorization header
// WHEN a request is made without an Authorization header
// THEN the system responds with HTTP 401 and JSON {"error": "missing authorization header"}
// ---------------------------------------------------------------------------
// @spec AUTH-014
#[tokio::test]
async fn rejects_missing_authorization_header() {
    let state = empty_state();
    let (base_url, _handle) =
        spawn_authenticated_server(state, "test-api-key-1234".to_string()).await;

    let client = reqwest::Client::new();
    let resp = client
        .get(format!("{}/status", base_url))
        .send()
        .await
        .expect("request should complete");

    assert_eq!(resp.status(), 401);

    let body: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(body["error"], "missing authorization header");
}

// ---------------------------------------------------------------------------
// Scenario: Invalid bearer token
// WHEN a request includes Authorization: Bearer <wrong_key>
// THEN the system responds with HTTP 401 and JSON {"error": "invalid api key"}
// ---------------------------------------------------------------------------
// @spec AUTH-016
#[tokio::test]
async fn rejects_invalid_bearer_token() {
    let state = empty_state();
    let (base_url, _handle) =
        spawn_authenticated_server(state, "test-api-key-1234".to_string()).await;

    let client = reqwest::Client::new();
    let resp = client
        .get(format!("{}/status", base_url))
        .header("Authorization", "Bearer wrong-key")
        .send()
        .await
        .expect("request should complete");

    assert_eq!(resp.status(), 401);

    let body: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(body["error"], "invalid api key");
}

// ---------------------------------------------------------------------------
// Scenario: Bearer token of a different length than the configured key
// WHEN a request includes Authorization: Bearer <token> whose length differs
//      from the daemon's API key
// THEN the system still responds with HTTP 401 and JSON {"error": "invalid api key"}
//      (guards against a constant-time comparison that mishandles unequal lengths)
// ---------------------------------------------------------------------------
// @spec AUTH-016, AUTH-018
#[tokio::test]
async fn rejects_bearer_token_of_different_length() {
    let state = empty_state();
    let (base_url, _handle) =
        spawn_authenticated_server(state, "test-api-key-1234".to_string()).await;

    let client = reqwest::Client::new();
    let resp = client
        .get(format!("{}/status", base_url))
        .header("Authorization", "Bearer short")
        .send()
        .await
        .expect("request should complete");

    assert_eq!(resp.status(), 401);

    let body: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(body["error"], "invalid api key");
}

// ---------------------------------------------------------------------------
// Scenario: Malformed authorization header
// WHEN a request includes an Authorization header that does not start with "Bearer "
// THEN the system responds with HTTP 401 and JSON {"error": "invalid authorization format"}
// ---------------------------------------------------------------------------
// @spec AUTH-015
#[tokio::test]
async fn rejects_malformed_authorization_header() {
    let state = empty_state();
    let (base_url, _handle) =
        spawn_authenticated_server(state, "test-api-key-1234".to_string()).await;

    let client = reqwest::Client::new();
    let resp = client
        .get(format!("{}/status", base_url))
        .header("Authorization", "Basic abc123")
        .send()
        .await
        .expect("request should complete");

    assert_eq!(resp.status(), 401);

    let body: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(body["error"], "invalid authorization format");
}

// ---------------------------------------------------------------------------
// Scenario: Valid bearer token
// WHEN a request includes Authorization: Bearer <valid_key>
// THEN the request proceeds to the route handler normally (200)
// ---------------------------------------------------------------------------
// @spec AUTH-013
#[tokio::test]
async fn accepts_valid_bearer_token() {
    let state = empty_state();
    let (base_url, _handle) =
        spawn_authenticated_server(state, "test-api-key-1234".to_string()).await;

    let client = reqwest::Client::new();
    let resp = client
        .get(format!("{}/status", base_url))
        .header("Authorization", "Bearer test-api-key-1234")
        .send()
        .await
        .expect("request should complete");

    assert_eq!(resp.status(), 200);
}
