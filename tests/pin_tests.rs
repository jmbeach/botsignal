mod common;

use botsignal::models::{AppState, State};
use std::sync::{Arc, Mutex};

/// Spin up the daemon on a random port and return the base URL.
async fn start_server() -> String {
    let state: AppState = Arc::new(Mutex::new(State::with_platform(
        botsignal::platform::NoopPlatform,
    )));
    let app = botsignal::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

/// Helper: register a session via POST /session-add.
async fn register_session(client: &reqwest::Client, base: &str, session_id: &str) {
    client
        .post(format!("{base}/session-add"))
        .json(&common::session_add_request(session_id))
        .send()
        .await
        .unwrap();
}

// ---------------------------------------------------------------------------
// Test 1: New session defaults to pinned=false
// ---------------------------------------------------------------------------

// @spec REG-011, REG-004
#[tokio::test]
async fn new_session_defaults_to_pinned_false() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    register_session(&client, &base, "pin-default").await;

    let raw: serde_json::Value = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let pinned = raw["claudes"][0]["pinned"].as_bool();
    assert_eq!(
        pinned,
        Some(false),
        "New session should default to pinned=false, got: {:?}",
        pinned
    );
}

// ---------------------------------------------------------------------------
// Test 2: POST /pin with pinned=true sets pinned and returns 200
// ---------------------------------------------------------------------------

// @spec REG-021
#[tokio::test]
async fn pin_session_sets_pinned_true_returns_200() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    register_session(&client, &base, "pin-true-sess").await;

    let resp = client
        .post(format!("{base}/pin"))
        .json(&serde_json::json!({
            "session_id": "pin-true-sess",
            "pinned": true
        }))
        .send()
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        200,
        "POST /pin for existing session should return 200"
    );

    let raw: serde_json::Value = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let pinned = raw["claudes"][0]["pinned"].as_bool();
    assert_eq!(
        pinned,
        Some(true),
        "Session should be pinned=true after POST /pin, got: {:?}",
        pinned
    );
}

// ---------------------------------------------------------------------------
// Test 3: Unpin session sets pinned=false and returns 200
// ---------------------------------------------------------------------------

// @spec REG-021
#[tokio::test]
async fn unpin_session_sets_pinned_false_returns_200() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    register_session(&client, &base, "unpin-sess").await;

    // Pin first
    client
        .post(format!("{base}/pin"))
        .json(&serde_json::json!({
            "session_id": "unpin-sess",
            "pinned": true
        }))
        .send()
        .await
        .unwrap();

    // Now unpin
    let resp = client
        .post(format!("{base}/pin"))
        .json(&serde_json::json!({
            "session_id": "unpin-sess",
            "pinned": false
        }))
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200, "POST /pin to unpin should return 200");

    let raw: serde_json::Value = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let pinned = raw["claudes"][0]["pinned"].as_bool();
    assert_eq!(
        pinned,
        Some(false),
        "Session should be pinned=false after unpinning, got: {:?}",
        pinned
    );
}

// @spec REG-021
#[tokio::test]
async fn pinning_leaves_last_updated_as_it_was() {
    let base = start_server().await;
    let client = reqwest::Client::new();
    register_session(&client, &base, "a").await;
    let last_updated = || async {
        let status = client.get(format!("{base}/status")).send().await.unwrap();
        let status: serde_json::Value = status.json().await.unwrap();
        status["claudes"][0]["last_updated"].clone()
    };
    let before = last_updated().await;
    assert!(before.is_string());

    client
        .post(format!("{base}/pin"))
        .json(&serde_json::json!({"session_id": "a", "pinned": true}))
        .send()
        .await
        .unwrap();

    assert_eq!(last_updated().await, before);
}

// ---------------------------------------------------------------------------
// Test 4: POST /pin for unknown session returns 404
// ---------------------------------------------------------------------------

// @spec REG-022
#[tokio::test]
async fn pin_unknown_session_returns_404() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    let resp = client
        .post(format!("{base}/pin"))
        .json(&serde_json::json!({
            "session_id": "nonexistent-session",
            "pinned": true
        }))
        .send()
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        404,
        "POST /pin for nonexistent session should return 404"
    );
}

// ---------------------------------------------------------------------------
// Test 5: pinned field is included in status response
// ---------------------------------------------------------------------------

// @spec REG-004
#[tokio::test]
async fn pinned_field_included_in_status_response() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    register_session(&client, &base, "pinned-field-sess").await;

    let raw: serde_json::Value = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let session = &raw["claudes"][0];
    assert!(
        session.get("pinned").is_some(),
        "Status response session object should contain a 'pinned' key, got keys: {:?}",
        session.as_object().map(|o| o.keys().collect::<Vec<_>>())
    );
}
