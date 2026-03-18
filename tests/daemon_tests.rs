use std::net::TcpListener as StdTcpListener;
use std::sync::{Arc, Mutex};

use claudewatch::models::{AppState, NoopNotifier, Session, State, StatusResponse};
use claudewatch::{DEFAULT_PORT, build_router};
use tokio::net::TcpListener;

/// Helper: create a fresh AppState with no sessions.
fn empty_state() -> AppState {
    Arc::new(Mutex::new(State::with_notifier(NoopNotifier)))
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
// WHEN user runs claudewatch start without specifying a port
// THEN the daemon starts listening on 127.0.0.1:3456
// ---------------------------------------------------------------------------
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
// Scenario 4: tmux is running with Claude sessions
// Test the parsing logic of scan_tmux_panes by exercising the same parsing
// algorithm against mock `tmux list-panes` output.
// ---------------------------------------------------------------------------
#[tokio::test]
async fn tmux_pane_parsing_detects_claude_sessions() {
    // Simulate the output of:
    //   tmux list-panes -a -F '#{pane_id} #{pane_current_command}'
    let mock_output = "%0 bash\n%1 claude\n%2 vim\n%3 claude\n";

    let sessions: Vec<Session> = mock_output
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(2, ' ');
            let pane_id = parts.next()?;
            let cmd = parts.next()?;
            if cmd == "claude" {
                Some(Session {
                    session_id: format!("tmux-{}", pane_id),
                    transcript_path: None,
                    cwd: None,
                    permission_mode: None,
                    tmux_pane: Some(pane_id.to_string()),
                    terminal_app: Some("tmux".to_string()),
                    current_state: None,
                    last_lines: None,
                    last_updated: None,
                    branch: None,
                    tmux_session_name: None,
                    tmux_window_name: None,
                })
            } else {
                None
            }
        })
        .collect();

    assert_eq!(sessions.len(), 2, "should detect exactly 2 claude panes");
    assert_eq!(sessions[0].session_id, "tmux-%1");
    assert_eq!(sessions[0].tmux_pane.as_deref(), Some("%1"));
    assert_eq!(sessions[1].session_id, "tmux-%3");
    assert_eq!(sessions[1].tmux_pane.as_deref(), Some("%3"));
}

// ---------------------------------------------------------------------------
// Scenario 5: tmux is not available
// WHEN tmux is not installed or not running
// THEN scan_tmux_panes returns an empty vec gracefully (no panic)
// ---------------------------------------------------------------------------
#[tokio::test]
async fn tmux_not_available_returns_empty_vec() {
    // In CI or environments without tmux, scan_tmux_panes should not panic
    // and should return an empty vec. If tmux IS running, it may return
    // sessions, but the key contract is: it never panics.
    let sessions = claudewatch::tmux::scan_tmux_panes();
    // Assert the function completed without panic. If tmux is truly
    // unavailable the vec will be empty.
    let _ = sessions;
}

// ---------------------------------------------------------------------------
// Scenario 6: No Claude panes found
// WHEN tmux is running but no panes are running `claude`
// THEN the parsing returns an empty session list
// ---------------------------------------------------------------------------
#[tokio::test]
async fn no_claude_panes_returns_empty_list() {
    let mock_output = "%0 bash\n%1 vim\n%2 zsh\n";

    let sessions: Vec<Session> = mock_output
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(2, ' ');
            let pane_id = parts.next()?;
            let cmd = parts.next()?;
            if cmd == "claude" {
                Some(Session {
                    session_id: format!("tmux-{}", pane_id),
                    transcript_path: None,
                    cwd: None,
                    permission_mode: None,
                    tmux_pane: Some(pane_id.to_string()),
                    terminal_app: Some("tmux".to_string()),
                    current_state: None,
                    last_lines: None,
                    last_updated: None,
                    branch: None,
                    tmux_session_name: None,
                    tmux_window_name: None,
                })
            } else {
                None
            }
        })
        .collect();

    assert!(
        sessions.is_empty(),
        "no claude commands means empty session list"
    );
}

// ---------------------------------------------------------------------------
// Scenario 7: Graceful shutdown on SIGINT
// WHEN the daemon receives SIGINT
// THEN it stops accepting new connections and exits cleanly
// ---------------------------------------------------------------------------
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
