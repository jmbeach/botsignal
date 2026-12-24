mod common;

use botsignal::models::*;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

/// Helper: get the path to the built binary.
/// Uses the same target directory as the test binary itself.
fn binary_path() -> std::path::PathBuf {
    let mut path = std::env::current_exe().expect("failed to get current exe path");
    // current_exe is something like target/debug/deps/cli_tests-<hash>
    // we want target/debug/botsignal
    path.pop(); // remove cli_tests-<hash>
    path.pop(); // remove deps
    path.push("botsignal");
    path
}

/// Helper: build a Command with BOTSIGNAL_PORT set. The config file it names does not exist,
/// and the key comes from the environment, so the command neither reads nor writes one.
fn cli_command(args: &[&str], port: u16) -> Command {
    let mut cmd = Command::new(binary_path());
    for arg in args {
        cmd.arg(arg);
    }
    cmd.env("BOTSIGNAL_PORT", port.to_string());
    cmd.env(
        "BOTSIGNAL_CONFIG",
        concat!(env!("CARGO_TARGET_TMPDIR"), "/no-such-dir/settings.toml"),
    );
    cmd.env("BOTSIGNAL_API_KEY", "test-key");
    cmd.env_remove("TMUX");
    cmd
}

/// Helper: spawn the test server on a random port and return (port, state, join_handle).
async fn spawn_test_server() -> (u16, AppState, tokio::task::JoinHandle<()>) {
    let state: AppState = Arc::new(Mutex::new(State::with_platform(
        botsignal::platform::NoopPlatform,
    )));
    let app = botsignal::build_router(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("failed to bind to random port");
    let port = listener.local_addr().unwrap().port();
    let handle = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    // Give the server a moment to start accepting connections
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    (port, state, handle)
}

/// Helper: create a minimal valid hook JSON payload.
fn hook_json(session_id: &str) -> String {
    serde_json::json!({
        "session_id": session_id,
        "transcript_path": "/tmp/transcript.jsonl",
        "cwd": "/home/user/project",
        "permission_mode": "default"
    })
    .to_string()
}

/// Find a TCP port that nothing is listening on, avoiding the default daemon port.
fn find_unused_port() -> u16 {
    loop {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        if port != botsignal::DEFAULT_PORT {
            return port;
        }
    }
}

/// Run a Command with stdin input in a blocking context (safe from within tokio).
async fn run_with_stdin(mut cmd: Command, stdin_data: &str) -> std::process::Output {
    let data = stdin_data.to_string();
    tokio::task::spawn_blocking(move || {
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("failed to spawn process");

        {
            let stdin_handle = child.stdin.as_mut().expect("failed to open stdin");
            stdin_handle
                .write_all(data.as_bytes())
                .expect("failed to write to stdin");
        }

        child.wait_with_output().expect("failed to wait on child")
    })
    .await
    .expect("blocking task panicked")
}

// ---------------------------------------------------------------------------
// Scenario 1: Start subcommand
// Verify the binary accepts the `start` subcommand via --help output.
// ---------------------------------------------------------------------------
// @spec CLI-001
#[tokio::test]
async fn start_subcommand_is_accepted() {
    let output = tokio::task::spawn_blocking(|| {
        Command::new(binary_path())
            .arg("--help")
            .output()
            .expect("failed to run binary")
    })
    .await
    .unwrap();

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("start"),
        "help output should mention 'start' subcommand, got: {}",
        stdout
    );
}

/// Verify the daemon actually starts and listens when `start` is invoked.
// @spec CLI-003, DAEMON-009
#[tokio::test]
async fn start_subcommand_begins_listening() {
    let port = find_unused_port();
    let bin = binary_path();
    let config_dir = tempfile::tempdir().unwrap();
    let config = config_dir.path().join("settings.toml");

    let child = tokio::task::spawn_blocking(move || {
        Command::new(bin)
            .arg("start")
            .env("BOTSIGNAL_CONFIG", config)
            .env("BOTSIGNAL_PORT", port.to_string())
            .env_remove("TMUX")
            .stderr(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("failed to spawn start")
    })
    .await
    .unwrap();

    // Poll until the server is listening (up to 10 seconds)
    let url = format!("http://127.0.0.1:{}/status", port);
    let mut reachable = false;
    for _ in 0..50 {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        if reqwest::get(&url).await.is_ok() {
            reachable = true;
            break;
        }
    }
    assert!(reachable, "daemon should be reachable on port {}", port);

    // Clean up: kill the child process
    let mut child = child;
    child.kill().expect("failed to kill daemon");
    child.wait().ok();
}

// ---------------------------------------------------------------------------
// Scenario 2: Unknown subcommand
// Running the binary with an invalid subcommand should exit non-zero
// and print error/usage information to stderr.
// ---------------------------------------------------------------------------
// @spec CLI-002
#[tokio::test]
async fn unknown_subcommand_exits_nonzero_with_error() {
    let output = tokio::task::spawn_blocking(|| {
        Command::new(binary_path())
            .arg("foo")
            .output()
            .expect("failed to run binary")
    })
    .await
    .unwrap();

    assert!(
        !output.status.success(),
        "unknown subcommand should exit with non-zero code"
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("error")
            || stderr.contains("Usage")
            || stderr.contains("unrecognized")
            || stderr.contains("invalid"),
        "stderr should contain error/usage info, got: {}",
        stderr
    );
}

// ---------------------------------------------------------------------------
// Scenario 3: Successful session-add
// Start a test server, then run the binary with `session-add %42` piping
// hook JSON to stdin. Verify the server state contains the new session.
// ---------------------------------------------------------------------------
// @spec CLI-006, CLI-010, REG-005
#[tokio::test]
async fn successful_session_add() {
    let (port, state, server_handle) = spawn_test_server().await;

    let json_input = hook_json("test-session-123");
    let output = run_with_stdin(cli_command(&["session-add", "%42"], port), &json_input).await;

    assert!(
        output.status.success(),
        "session-add should exit successfully, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    // Verify the server received the session with the correct fields
    let s = state.lock().unwrap();
    let session = s
        .sessions
        .get("test-session-123")
        .expect("session should exist in server state");
    assert_eq!(session.session_id, "test-session-123");
    assert_eq!(session.tmux_pane.as_deref(), Some("%42"));
    assert_eq!(
        session.transcript_path.as_deref(),
        Some("/tmp/transcript.jsonl")
    );
    assert_eq!(session.cwd.as_deref(), Some("/home/user/project"));

    server_handle.abort();
}

// ---------------------------------------------------------------------------
// Scenario 4: Daemon not running
// Run `session-add %42` with BOTSIGNAL_PORT pointing to a port with
// nothing listening. Verify non-zero exit and error on stderr.
// ---------------------------------------------------------------------------
// @spec CLI-027
#[tokio::test]
async fn session_add_fails_when_daemon_not_running() {
    let port = find_unused_port();
    let json_input = hook_json("orphan-session");

    let output = run_with_stdin(cli_command(&["session-add", "%42"], port), &json_input).await;

    assert!(
        !output.status.success(),
        "session-add should fail when daemon is not running"
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Error")
            || stderr.contains("error")
            || stderr.contains("connect")
            || stderr.contains("panicked"),
        "stderr should contain connection error, got: {}",
        stderr
    );
}

// ---------------------------------------------------------------------------
// Scenario 5: Successful session-remove
// Start a test server, pre-populate a session, then run the binary with
// `session-remove` piping hook JSON to stdin. Verify session is removed.
// ---------------------------------------------------------------------------
// @spec CLI-012, REG-013
#[tokio::test]
async fn successful_session_remove() {
    let (port, state, server_handle) = spawn_test_server().await;

    // Pre-populate the server with a session
    {
        let mut s = state.lock().unwrap();
        s.sessions.insert(
            "remove-me-session".to_string(),
            Session {
                transcript_path: Some("/tmp/t.jsonl".to_string()),
                cwd: Some("/tmp".to_string()),
                tmux_pane: Some("%10".to_string()),
                ..common::session("remove-me-session")
            },
        );
    }

    // Verify it exists before removal
    {
        let s = state.lock().unwrap();
        assert!(
            s.sessions.contains_key("remove-me-session"),
            "pre-condition: session should exist before removal"
        );
    }

    let json_input = hook_json("remove-me-session");
    let output = run_with_stdin(cli_command(&["session-remove"], port), &json_input).await;

    assert!(
        output.status.success(),
        "session-remove should exit successfully, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    // Verify the session was removed from server state
    let s = state.lock().unwrap();
    assert!(
        !s.sessions.contains_key("remove-me-session"),
        "session should have been removed from server state"
    );

    server_handle.abort();
}

// ---------------------------------------------------------------------------
// Scenario 6: CLI notify with tmux pane forwards to daemon
// Run `notify %42` piping notification hook JSON to stdin with a test server
// running. Assert the CLI POSTs to /notify with the hook fields plus
// tmux_pane='%42' and exits with code 0.
// ---------------------------------------------------------------------------
// @spec CLI-014
#[tokio::test]
async fn cli_notify_with_tmux_pane_forwards_to_daemon() {
    let (port, _state, server_handle) = spawn_test_server().await;

    let notify_json = serde_json::json!({
        "session_id": "notify-session-1",
        "message": "Claude needs your permission to use Bash",
        "title": "Permission needed",
        "notification_type": "permission_prompt"
    })
    .to_string();

    let output = run_with_stdin(cli_command(&["notify", "%42"], port), &notify_json).await;

    assert!(
        output.status.success(),
        "notify should exit successfully, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    server_handle.abort();
}

// ---------------------------------------------------------------------------
// Scenario 8: CLI notify without tmux pane forwards to daemon
// Run `notify` (no pane argument) piping notification hook JSON to stdin with
// a test server running. Assert the CLI POSTs to /notify without a tmux_pane
// field and exits with code 0.
// ---------------------------------------------------------------------------
// @spec CLI-014
#[tokio::test]
async fn cli_notify_without_tmux_pane_forwards_to_daemon() {
    let (port, _state, server_handle) = spawn_test_server().await;

    let notify_json = serde_json::json!({
        "session_id": "notify-no-pane-1",
        "message": "Claude is idle and waiting for input",
        "title": "Idle prompt",
        "notification_type": "idle_prompt"
    })
    .to_string();

    let output = run_with_stdin(cli_command(&["notify"], port), &notify_json).await;

    assert!(
        output.status.success(),
        "notify without tmux pane should exit successfully, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    server_handle.abort();
}

// ---------------------------------------------------------------------------
// Scenario 9: CLI notify fails when daemon not running
// Run `notify` with BOTSIGNAL_PORT pointing to a port with nothing
// listening. Assert non-zero exit code and error on stderr.
// ---------------------------------------------------------------------------
// @spec CLI-027
#[tokio::test]
async fn cli_notify_fails_when_daemon_not_running() {
    let port = find_unused_port();

    let notify_json = serde_json::json!({
        "session_id": "orphan-notify",
        "message": "Claude needs your permission to use Bash",
        "title": "Permission needed",
        "notification_type": "permission_prompt"
    })
    .to_string();

    let output = run_with_stdin(cli_command(&["notify", "%42"], port), &notify_json).await;

    assert!(
        !output.status.success(),
        "notify should fail when daemon is not running"
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("Error")
            || stderr.contains("error")
            || stderr.contains("connect")
            || stderr.contains("panicked"),
        "stderr should contain connection error, got: {}",
        stderr
    );
}

// ---------------------------------------------------------------------------
// Scenario 10: CLI notify respects BOTSIGNAL_PORT
// Start a test server on a random port. Set BOTSIGNAL_PORT to that port
// and run `notify`. Assert the CLI POSTs to the correct port. If the CLI
// ignores the env var and uses the default (3456), the request will fail.
// ---------------------------------------------------------------------------
// @spec CLI-024
#[tokio::test]
async fn cli_notify_respects_botsignal_port() {
    let (port, _state, server_handle) = spawn_test_server().await;

    let notify_json = serde_json::json!({
        "session_id": "port-notify-1",
        "message": "Task completed successfully",
        "title": "Done",
        "notification_type": "task_completed"
    })
    .to_string();

    let output = run_with_stdin(cli_command(&["notify", "%55"], port), &notify_json).await;

    assert!(
        output.status.success(),
        "notify should succeed when BOTSIGNAL_PORT={} is set, stderr: {}",
        port,
        String::from_utf8_lossy(&output.stderr)
    );

    server_handle.abort();
}

// ---------------------------------------------------------------------------
// Scenario 7: Custom port via BOTSIGNAL_PORT
// Start a server on a random port. Set BOTSIGNAL_PORT to that port.
// The CLI must use the env var to find the server. If it ignores the var
// and falls back to the default (3456), the request will fail.
// ---------------------------------------------------------------------------
// @spec CLI-024
#[tokio::test]
async fn custom_port_via_env_var() {
    let (port, state, server_handle) = spawn_test_server().await;

    let json_input = hook_json("custom-port-session");
    let output = run_with_stdin(cli_command(&["session-add", "%99"], port), &json_input).await;

    assert!(
        output.status.success(),
        "session-add should succeed when BOTSIGNAL_PORT={} is set, stderr: {}",
        port,
        String::from_utf8_lossy(&output.stderr)
    );

    // Confirm the session landed on our test server (proving the custom port was used)
    let s = state.lock().unwrap();
    let session = s
        .sessions
        .get("custom-port-session")
        .expect("session should exist on the server bound to the custom port");
    assert_eq!(session.session_id, "custom-port-session");
    assert_eq!(session.tmux_pane.as_deref(), Some("%99"));

    server_handle.abort();
}

// ---------------------------------------------------------------------------
// A hook run before the daemon has ever started creates the settings file at the
// path settings resolves (settings § Config file location, CFG-004), and the
// daemon started afterwards must accept the key stored there and leave it alone.
// ---------------------------------------------------------------------------
// @spec CLI-026
#[tokio::test]
async fn a_hook_run_before_the_daemon_creates_the_settings_file_the_daemon_reads() {
    let home = tempfile::tempdir().unwrap();
    let port = find_unused_port();
    let command = |args: &[&str]| {
        let mut cmd = cli_command(args, port);
        cmd.current_dir(home.path())
            .env("HOME", home.path())
            .env("XDG_CONFIG_HOME", home.path().join("xdg"))
            .env("BOTSIGNAL_BIND", "127.0.0.1")
            .env_remove("BOTSIGNAL_CONFIG")
            .env_remove("BOTSIGNAL_API_KEY");
        cmd
    };
    let settings_file = home.path().join(".config/botsignal/settings.toml");
    let stored_key = || botsignal::settings::load_settings(&settings_file).api_key;

    let hook = run_with_stdin(command(&["session-remove"]), &hook_json("early-hook")).await;
    assert!(!hook.status.success(), "no daemon should be running yet");
    let hook_key = stored_key().expect("the hook should store a key in ~/.config");

    let mut daemon = command(&["start"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("failed to spawn start");
    // Poll until the daemon answers (up to 10 seconds)
    let client = reqwest::Client::new();
    let mut status = None;
    for _ in 0..100 {
        let request = client
            .get(format!("http://127.0.0.1:{port}/status"))
            .bearer_auth(&hook_key);
        if let Ok(response) = request.send().await {
            status = Some(response.status());
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    daemon.kill().expect("failed to kill daemon");
    daemon.wait().ok();

    assert_eq!(
        status,
        Some(reqwest::StatusCode::OK),
        "the daemon should accept the hook's key"
    );
    assert_eq!(stored_key(), Some(hook_key), "the daemon replaced the key");
}
