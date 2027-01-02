mod common;

use botsignal::models::{AppState, Session, State};
use std::sync::{Arc, Mutex};

/// Collects everything logged through a subscriber writing to it.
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
// POST /navigate on a platform that cannot navigate
// ---------------------------------------------------------------------------

/// Pins reliance on how platform reports that it cannot navigate (platform
/// § The Platform trait and compile-time selection): the expected reason is
/// taken from `NoopPlatform` itself. Also pins that the reason is logged at
/// warn level, the same as a platform that tried and failed (REG-050) — in
/// the same test as the response assertions, so no other test in this binary
/// can race it to the shared `tracing::warn!` call site.
// @spec REG-051
#[tokio::test]
async fn navigating_on_a_platform_that_cannot_answers_501_with_its_reason() {
    use botsignal::platform::{NoopPlatform, Platform};

    let log = LogCapture::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_max_level(tracing::Level::WARN)
        .with_writer(move || writer.clone())
        .finish();
    // The server runs on this thread too, so its log lines are captured.
    let _guard = tracing::subscriber::set_default(subscriber);

    let mut state_inner = State::with_platform(NoopPlatform);
    state_inner.sessions.insert(
        "abc123".into(),
        Session {
            tmux_pane: Some("%42".into()),
            terminal_app: Some("Ghostty".into()),
            ..common::session("abc123")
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

    let reason = NoopPlatform
        .navigate_to_pane("Ghostty", "%42")
        .expect_err("NoopPlatform cannot navigate")
        .to_string();
    assert_eq!(resp.status(), 501);
    assert_eq!(
        resp.json::<serde_json::Value>().await.unwrap(),
        serde_json::json!({ "error": reason })
    );

    let logged = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(logged.contains("WARN"), "logged: {logged}");
    assert!(logged.contains(&reason), "logged: {logged}");
}

// ---------------------------------------------------------------------------
// cla-ub2q: POST /navigate returns 404 for unknown session
// ---------------------------------------------------------------------------

// @spec REG-030
#[tokio::test]
async fn navigate_returns_404_for_unknown_session() {
    let state: AppState = Arc::new(Mutex::new(State::with_platform(
        botsignal::platform::NoopPlatform,
    )));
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
            terminal_app: Some("Ghostty".into()),
            ..common::session("no-pane-session")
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
    let state: AppState = Arc::new(Mutex::new(State::with_platform(
        botsignal::platform::NoopPlatform,
    )));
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
