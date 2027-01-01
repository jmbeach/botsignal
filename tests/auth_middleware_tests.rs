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

#[derive(Clone, Default)]
struct LogCapture(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for LogCapture {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Scenario: What a rejection logs
// WHEN a request with an API key in its query string is rejected, for any reason
// THEN a warning names the method, path, and reason, and no log line at any
//      level holds the query string
// ---------------------------------------------------------------------------
// @spec AUTH-017
#[tokio::test]
async fn a_rejection_logs_the_path_but_never_the_query_string() {
    let log = LogCapture::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_max_level(tracing::Level::TRACE)
        .with_writer(move || writer.clone())
        .finish();
    // The server runs on this thread too, so its log lines are captured.
    let _guard = tracing::subscriber::set_default(subscriber);

    let (base_url, _handle) =
        spawn_authenticated_server(empty_state(), "test-api-key-1234".to_string()).await;
    let client = reqwest::Client::new();

    let rejections: [(Option<&[u8]>, &str); 4] = [
        (None, "missing authorization header"),
        (Some(b"Basic abc123"), "invalid authorization format"),
        (Some(b"Bearer \xff"), "invalid authorization format"),
        (Some(b"Bearer wrong-key"), "invalid api key"),
    ];
    for (authorization, reason) in rejections {
        log.0.lock().unwrap().clear();

        let mut request = client.get(format!("{base_url}/ws?token=test-api-key-1234"));
        if let Some(value) = authorization {
            request = request.header(
                "Authorization",
                reqwest::header::HeaderValue::from_bytes(value).unwrap(),
            );
        }
        let response = request.send().await.expect("request should complete");
        assert_eq!(response.status(), 401, "{reason}");

        let logged = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
        let warnings: Vec<&str> = logged.lines().filter(|l| l.contains("WARN")).collect();
        assert_eq!(warnings.len(), 1, "one warning for {reason}: {logged}");
        for part in ["GET", "/ws", reason] {
            assert!(warnings[0].contains(part), "{part} missing: {logged}");
        }
        for leaked in ["token=", "test-api-key-1234"] {
            assert!(!logged.contains(leaked), "{leaked} was logged: {logged}");
        }
    }
}
