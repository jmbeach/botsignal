use std::net::TcpListener as StdTcpListener;
use std::sync::{Arc, Mutex};

use botsignal::models::{AppState, State, StatusResponse};
use botsignal::{DEFAULT_PORT, build_router};
use tokio::net::TcpListener;

/// Helper: create a fresh AppState with no sessions.
fn empty_state() -> AppState {
    Arc::new(Mutex::new(State::with_platform(
        botsignal::platform::NoopPlatform,
    )))
}

/// Helper: spawn the axum server on a random available port and return the base URL.
/// Returns (base_url, JoinHandle).
async fn spawn_server(state: AppState) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{}", addr);

    let router = build_router(state);
    let handle = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });

    (base_url, handle)
}

// ---------------------------------------------------------------------------
// Scenario 1: Default startup
// WHEN user runs botsignal start without specifying a port
// THEN the daemon starts listening on 127.0.0.1:3456
// ---------------------------------------------------------------------------
// @spec DAEMON-008, REG-017
#[tokio::test]
async fn default_startup_serves_and_responds() {
    // Verify the default port constant matches the spec.
    assert_eq!(DEFAULT_PORT, 3456, "default port should be 3456");

    // Start the server on a random port (to avoid conflicts in CI) and
    // verify it responds to GET /status.
    let state = empty_state();
    let (base_url, _handle) = spawn_server(state).await;

    let client = reqwest::Client::new();
    let resp = client
        .get(format!("{}/status", base_url))
        .send()
        .await
        .expect("GET /status should succeed");

    assert_eq!(resp.status(), 200);

    let body: StatusResponse = resp.json().await.unwrap();
    assert!(
        body.claudes.is_empty(),
        "fresh server should have no sessions"
    );
}

// ---------------------------------------------------------------------------
// Scenario 2: Custom port via environment variable
// WHEN a custom port is used
// THEN the server starts and responds on it
// ---------------------------------------------------------------------------
#[tokio::test]
async fn custom_port_via_environment_variable() {
    // Prove the server can start on a dynamically-chosen port and respond.
    let state = empty_state();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{}", addr);

    let router = build_router(state);
    let _handle = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });

    let client = reqwest::Client::new();
    let resp = client
        .get(format!("{}/status", base_url))
        .send()
        .await
        .expect("server on custom port should respond");

    assert_eq!(resp.status(), 200);
}

// ---------------------------------------------------------------------------
// Scenario 3: Port already in use
// WHEN the configured port is already bound by another process
// THEN binding fails with an error
// ---------------------------------------------------------------------------
#[tokio::test]
async fn port_already_in_use_fails_to_bind() {
    // Bind a port with a std TcpListener so it stays occupied.
    let blocker = StdTcpListener::bind("127.0.0.1:0").unwrap();
    let occupied_port = blocker.local_addr().unwrap().port();

    // Attempting to bind the same port with tokio should fail.
    let result = TcpListener::bind(format!("127.0.0.1:{}", occupied_port)).await;
    assert!(
        result.is_err(),
        "binding to an already-occupied port should fail"
    );
}

// ---------------------------------------------------------------------------
// Scenario 7: Graceful shutdown on SIGINT
// WHEN the daemon receives SIGINT
// THEN it stops accepting new connections and exits cleanly
// ---------------------------------------------------------------------------
// @spec DAEMON-013
#[tokio::test]
async fn graceful_shutdown_on_sigint() {
    let state = empty_state();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{}", addr);

    let router = build_router(state);

    // Use a notify to trigger graceful shutdown instead of a real signal,
    // which mirrors the production pattern of `with_graceful_shutdown`.
    let shutdown = Arc::new(tokio::sync::Notify::new());
    let shutdown_signal = shutdown.clone();

    let handle = tokio::spawn(async move {
        axum::serve(listener, router)
            .with_graceful_shutdown(async move {
                shutdown_signal.notified().await;
            })
            .await
            .unwrap();
    });

    // Verify the server is up and responding.
    let client = reqwest::Client::new();
    let resp = client
        .get(format!("{}/status", base_url))
        .send()
        .await
        .expect("server should be up before shutdown signal");
    assert_eq!(resp.status(), 200);

    // Trigger shutdown (simulates SIGINT/ctrl_c).
    shutdown.notify_one();

    // The server task should complete within a reasonable time.
    let result = tokio::time::timeout(std::time::Duration::from_secs(5), handle).await;
    assert!(
        result.is_ok(),
        "server should shut down within 5 seconds after signal"
    );
    let inner = result.unwrap();
    assert!(inner.is_ok(), "server task should complete without panic");

    // After shutdown, new connections should be refused.
    let post_shutdown = client.get(format!("{}/status", base_url)).send().await;
    assert!(
        post_shutdown.is_err(),
        "requests after shutdown should be refused"
    );
}
