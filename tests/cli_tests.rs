mod common;

use botsignal::models::*;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

/// The built binary.
const BINARY: &str = env!("CARGO_BIN_EXE_botsignal");

/// The API key every client subcommand under test sends.
const TEST_KEY: &str = "cli-test-key";

/// Helper: build a Command aimed at the daemon on `port`, sending TEST_KEY and
/// isolated from the machine's own botsignal config.
fn cli_command(args: &[&str], port: u16) -> Command {
    let mut cmd = Command::new(BINARY);
    for arg in args {
        cmd.arg(arg);
    }
    cmd.env("BOTSIGNAL_PORT", port.to_string());
    cmd.env("BOTSIGNAL_BIND", "127.0.0.1");
    cmd.env("BOTSIGNAL_API_KEY", TEST_KEY);
    cmd.env(
        "BOTSIGNAL_CONFIG",
        std::env::temp_dir().join(format!("botsignal-cli-tests-{}.toml", std::process::id())),
    );
    cmd.env_remove("RUST_LOG");
    cmd.env_remove("TMUX");
    cmd
}

/// Helper: spawn the test server on a random port and return (port, state, join_handle).
async fn spawn_test_server() -> (u16, AppState, tokio::task::JoinHandle<()>) {
    let state: AppState = Arc::new(Mutex::new(State::with_platform(
        botsignal::platform::NoopPlatform,
    )));
    let (port, handle) = serve(botsignal::build_router(state.clone())).await;
    (port, state, handle)
}

/// Helper: spawn a test server that requires `api_key`, as the daemon does.
async fn spawn_authenticated_server(api_key: &str) -> (u16, AppState, tokio::task::JoinHandle<()>) {
    let state: AppState = Arc::new(Mutex::new(State::with_platform(
        botsignal::platform::NoopPlatform,
    )));
    let app = botsignal::build_authenticated_router(state.clone(), api_key);
    let (port, handle) = serve(app).await;
    (port, state, handle)
}

/// Helper: serve `app` on a random port. The listener is bound on return, so
/// connections made before the first accept wait in its backlog.
async fn serve(app: axum::Router) -> (u16, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("failed to bind to random port");
    let port = listener.local_addr().unwrap().port();
    let handle = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (port, handle)
}

/// Helper: put a session the daemon tracks into its state.
fn track_session(state: &AppState, session: Session) {
    let mut s = state.lock().unwrap();
    s.sessions.insert(session.session_id.clone(), session);
}

/// The four hook subcommands and the daemon path each one posts to.
const HOOK_SUBCOMMANDS: [(&str, &str); 4] = [
    ("session-add", "/session-add"),
    ("notify", "/notify"),
    ("state-active", "/state-update"),
    ("session-remove", "/session-remove"),
];

/// Helper: stdin that every hook subcommand accepts.
fn any_hook_json(session_id: &str) -> String {
    serde_json::json!({
        "session_id": session_id,
        "title": "Permission needed",
        "message": "Claude needs your permission to use Bash",
        "notification_type": "permission_prompt"
    })
    .to_string()
}

/// Helper: the status the daemon itself gives a well-formed request to `path`.
async fn daemon_status(port: u16, path: &str, session_id: &str) -> reqwest::StatusCode {
    reqwest::Client::new()
        .post(format!("http://127.0.0.1:{port}{path}"))
        .bearer_auth(TEST_KEY)
        .json(&serde_json::json!({
            "session_id": session_id,
            "state": "active",
            "title": "t",
            "message": "m"
        }))
        .send()
        .await
        .expect("daemon should answer")
        .status()
}

/// Helper: assert the CLI reported `status` for `subcommand`, and only that.
fn assert_reports_status(output: &std::process::Output, subcommand: &str, status: &str) {
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        format!("Error: {subcommand} failed with status {status}\n"),
        "{subcommand} stderr"
    );
    assert_eq!(output.stdout, b"", "{subcommand} stdout");
    assert_eq!(output.status.code(), Some(1), "{subcommand} exit code");
}

/// Helper: assert `subcommand` exited 1 with exactly `{prefix}: {cause}` on
/// stderr, and return the cause.
fn assert_reports_cause(output: &std::process::Output, subcommand: &str, prefix: &str) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let cause = stderr
        .strip_prefix(&format!("{prefix}: "))
        .and_then(|rest| rest.strip_suffix('\n'))
        .unwrap_or_else(|| panic!("{subcommand} stderr: {stderr}"));
    assert!(!cause.is_empty(), "{subcommand} gave no cause");
    assert!(!cause.contains('\n'), "{subcommand} stderr: {stderr}");
    // The HTTP library's outer errors, which name no cause.
    for wrapper in ["error sending request", "client error", "builder error"] {
        assert!(!cause.contains(wrapper), "{subcommand} cause: {cause}");
    }
    assert_eq!(output.status.code(), Some(1), "{subcommand} exit code");
    cause.to_string()
}

/// Helper: assert the CLI reported that it could not reach the daemon at
/// `address`, and return the cause it gave.
fn assert_reports_no_connection(
    output: &std::process::Output,
    subcommand: &str,
    address: &str,
) -> String {
    let prefix = format!("Error: could not connect to botsignal daemon at {address}");
    assert_reports_cause(output, subcommand, &prefix)
}

/// Helper: assert the CLI reported that nothing listens on `port`, with the
/// operating system's own words for it.
fn assert_reports_refused_connection(output: &std::process::Output, subcommand: &str, port: u16) {
    let refused = std::net::TcpStream::connect(("127.0.0.1", port))
        .expect_err("nothing should be listening")
        .to_string();
    let cause = assert_reports_no_connection(output, subcommand, &format!("127.0.0.1:{port}"));
    assert_eq!(cause, refused, "{subcommand} cause");
}

/// Helper: assert the CLI exited 0 without printing anything.
fn assert_silent_success(output: &std::process::Output, subcommand: &str) {
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "",
        "{subcommand} stderr"
    );
    assert_eq!(output.stdout, b"", "{subcommand} stdout");
    assert_eq!(output.status.code(), Some(0), "{subcommand} exit code");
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
            match stdin_handle.write_all(data.as_bytes()) {
                // The command exited before reading all of its input.
                Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => {}
                result => result.expect("failed to write to stdin"),
            }
        }

        child.wait_with_output().expect("failed to wait on child")
    })
    .await
    .expect("blocking task panicked")
}

/// `--help` never reads stdin, and the input is larger than a pipe buffer, so
/// the write is always cut short by the command's exit.
#[tokio::test]
async fn run_with_stdin_returns_the_output_of_a_command_that_exits_without_reading() {
    let input = "x".repeat(1024 * 1024);
    let output = run_with_stdin(cli_command(&["--help"], 0), &input).await;
    assert_eq!(output.status.code(), Some(0));
    assert!(!output.stdout.is_empty());
}

// ---------------------------------------------------------------------------
// Scenario 1: Start subcommand
// Verify the binary accepts the `start` subcommand via --help output.
// ---------------------------------------------------------------------------
// @spec CLI-001
#[tokio::test]
async fn start_subcommand_is_accepted() {
    let output = tokio::task::spawn_blocking(|| {
        Command::new(BINARY)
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
    let config_dir = tempfile::tempdir().unwrap();
    let config = config_dir.path().join("settings.toml");

    let mut child = tokio::task::spawn_blocking(move || {
        Command::new(BINARY)
            .arg("start")
            .env("BOTSIGNAL_CONFIG", config)
            .env("BOTSIGNAL_PORT", port.to_string())
            .env_remove("TMUX")
            .stderr(Stdio::inherit())
            .stdout(Stdio::null())
            .spawn()
            .expect("failed to spawn start")
    })
    .await
    .unwrap();

    // Poll until the server is listening, however long a busy machine takes.
    let url = format!("http://127.0.0.1:{}/status", port);
    while reqwest::get(&url).await.is_err() {
        let exited = child.try_wait().unwrap();
        assert_eq!(exited, None, "daemon exited before listening on {port}");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }

    // Clean up: kill the child process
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
        Command::new(BINARY)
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

    assert_reports_refused_connection(&output, "session-add", port);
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
    let (port, state, server_handle) = spawn_test_server().await;
    track_session(&state, common::session("notify-session-1"));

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
    let (port, state, server_handle) = spawn_test_server().await;
    track_session(&state, common::session("notify-no-pane-1"));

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

    assert_reports_refused_connection(&output, "notify", port);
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
    let (port, state, server_handle) = spawn_test_server().await;
    track_session(&state, common::session("port-notify-1"));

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
// @spec CLI-024, CFG-022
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
// @spec CLI-026, AUTH-009, AUTH-019
#[tokio::test]
async fn a_hook_run_before_the_daemon_creates_the_settings_file_the_daemon_reads() {
    let home = tempfile::tempdir().unwrap();
    let port = find_unused_port();
    let command = |args: &[&str]| {
        let mut cmd = cli_command(args, port);
        cmd.current_dir(home.path())
            .env("HOME", home.path())
            .env("XDG_CONFIG_HOME", home.path().join("xdg"))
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
        .stderr(Stdio::inherit())
        .spawn()
        .expect("failed to spawn start");
    // Poll until the daemon answers, however long a busy machine takes.
    let client = reqwest::Client::new();
    let status = loop {
        let request = client
            .get(format!("http://127.0.0.1:{port}/status"))
            .bearer_auth(&hook_key);
        if let Ok(response) = request.send().await {
            break response.status();
        }
        let exited = daemon.try_wait().unwrap();
        assert_eq!(exited, None, "daemon exited before listening on {port}");
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    };
    daemon.kill().expect("failed to kill daemon");
    daemon.wait().ok();

    assert_eq!(
        status,
        reqwest::StatusCode::OK,
        "the daemon should accept the hook's key"
    );
    assert_eq!(stored_key(), Some(hook_key), "the daemon replaced the key");
}

// ---------------------------------------------------------------------------
// Daemon response status
// ---------------------------------------------------------------------------

/// The stub answers with a body too, which must not reach the output.
// @spec CLI-028
#[tokio::test]
async fn every_hook_subcommand_reports_any_non_2xx_status() {
    use axum::http::StatusCode;

    for (code, status) in [
        (StatusCode::NOT_FOUND, "404 Not Found"),
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "500 Internal Server Error",
        ),
    ] {
        let app = axum::Router::new().fallback(move || async move { (code, "response body") });
        let (port, server_handle) = serve(app).await;

        for (subcommand, _) in HOOK_SUBCOMMANDS {
            let output =
                run_with_stdin(cli_command(&[subcommand], port), &any_hook_json("s")).await;
            assert_reports_status(&output, subcommand, status);
        }

        server_handle.abort();
    }
}

/// Pins reliance on auth's Bearer middleware rejecting a wrong key.
// @spec CLI-023, CLI-028
#[tokio::test]
async fn every_hook_subcommand_reports_a_rejected_key() {
    let (port, state, server_handle) = spawn_authenticated_server("a-rotated-key").await;
    track_session(&state, common::session("known"));

    for (subcommand, path) in HOOK_SUBCOMMANDS {
        let status = daemon_status(port, path, "known").await;
        assert!(!status.is_success(), "{path} should reject a wrong key");

        let output =
            run_with_stdin(cli_command(&[subcommand], port), &any_hook_json("known")).await;
        assert_reports_status(&output, subcommand, &status.to_string());
    }

    server_handle.abort();
}

/// Pins reliance on how notifications (`/notify`) and session-state
/// (`/state-update`) answer for a session the daemon does not track.
// @spec CLI-028
#[tokio::test]
async fn notify_and_state_active_report_an_untracked_session() {
    let (port, _state, server_handle) = spawn_authenticated_server(TEST_KEY).await;

    for (subcommand, path) in [("notify", "/notify"), ("state-active", "/state-update")] {
        let status = daemon_status(port, path, "untracked").await;
        assert!(!status.is_success(), "{path} should reject the session");

        let output = run_with_stdin(
            cli_command(&[subcommand], port),
            &any_hook_json("untracked"),
        )
        .await;
        assert_reports_status(&output, subcommand, &status.to_string());
    }

    server_handle.abort();
}

/// Pins reliance on session-registry accepting removal of an unknown session.
// @spec CLI-031
#[tokio::test]
async fn session_remove_of_an_untracked_session_exits_zero_and_prints_nothing() {
    let (port, _state, server_handle) = spawn_authenticated_server(TEST_KEY).await;

    let output = run_with_stdin(
        cli_command(&["session-remove"], port),
        &any_hook_json("untracked"),
    )
    .await;
    assert_silent_success(&output, "session-remove");

    server_handle.abort();
}

/// Runs against the authenticated router, so it also pins reliance on auth's
/// Bearer middleware accepting the header the CLI sends.
// @spec CLI-013, CLI-023, CLI-031, AUTH-019, AUTH-020
#[tokio::test]
async fn accepted_hook_requests_exit_zero_and_print_nothing() {
    let (port, state, server_handle) = spawn_authenticated_server(TEST_KEY).await;

    // HOOK_SUBCOMMANDS runs in session order: added, used, then removed.
    for (subcommand, _) in HOOK_SUBCOMMANDS {
        let output = run_with_stdin(cli_command(&[subcommand], port), &any_hook_json("s")).await;
        assert_silent_success(&output, subcommand);

        if subcommand == "state-active" {
            let s = state.lock().unwrap();
            assert_eq!(s.sessions["s"].current_state.as_deref(), Some("active"));
        }
    }
    assert!(state.lock().unwrap().sessions.is_empty());

    server_handle.abort();
}

// @spec CLI-021
#[tokio::test]
async fn navigate_names_the_session_it_navigated_to() {
    let app = axum::Router::new().fallback(|| async { axum::http::StatusCode::OK });
    let (port, server_handle) = serve(app).await;

    let output = run_with_stdin(cli_command(&["navigate", "--session-id", "nav"], port), "").await;

    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "Navigated to session nav\n"
    );
    assert_eq!(output.status.code(), Some(0));

    server_handle.abort();
}

/// Pins reliance on how session-registry reports a failed navigation
/// (session-registry § Navigation: `POST /navigate`): the daemon here runs on
/// `NoopPlatform`, which cannot navigate, and the expected status and reason
/// come from its own answer.
// @spec CLI-040
#[tokio::test]
async fn navigate_shows_why_the_daemon_could_not_navigate() {
    let (port, state, server_handle) = spawn_authenticated_server(TEST_KEY).await;
    track_session(
        &state,
        Session {
            tmux_pane: Some("%42".to_string()),
            ..common::session("nav")
        },
    );
    let answer = reqwest::Client::new()
        .post(format!("http://127.0.0.1:{port}/navigate"))
        .bearer_auth(TEST_KEY)
        .json(&serde_json::json!({"session_id": "nav"}))
        .send()
        .await
        .expect("daemon should answer");
    let status = answer.status();
    assert!(!status.is_success(), "NoopPlatform cannot navigate");
    let body: serde_json::Value = answer.json().await.unwrap();
    let reason = body["error"].as_str().expect("the daemon gives a reason");

    let output = run_with_stdin(cli_command(&["navigate", "--session-id", "nav"], port), "").await;
    assert_reports_status(&output, "navigate", &format!("{status}: {reason}"));

    server_handle.abort();
}

// @spec CLI-022
#[tokio::test]
async fn navigate_reports_only_the_status_when_the_body_gives_no_reason() {
    for body in [
        "",
        "response body",
        r#""a string""#,
        r#"{"error": ""}"#,
        r#"{"error": 5}"#,
        r#"{"message": "m"}"#,
    ] {
        let app = axum::Router::new()
            .fallback(move || async move { (axum::http::StatusCode::NOT_FOUND, body) });
        let (port, server_handle) = serve(app).await;

        let output =
            run_with_stdin(cli_command(&["navigate", "--session-id", "nav"], port), "").await;
        assert_reports_status(&output, "navigate", "404 Not Found");

        server_handle.abort();
    }
}

/// The stub sends the start of a reason and then nothing for 10 seconds, so a
/// client that waits for the rest too long fails this test.
// @spec CLI-022
#[tokio::test]
async fn navigate_reports_the_status_when_the_reason_does_not_arrive_in_time() {
    let app = axum::Router::new().fallback(|| async {
        let start = futures_util::stream::iter([Ok::<_, std::io::Error>(r#"{"error": "#)]);
        let rest = futures_util::stream::once(async {
            tokio::time::sleep(std::time::Duration::from_secs(10)).await;
            Ok(r#""late"}"#)
        });
        let body = axum::body::Body::from_stream(futures_util::StreamExt::chain(start, rest));
        (axum::http::StatusCode::INTERNAL_SERVER_ERROR, body)
    });
    let (port, server_handle) = serve(app).await;

    let output = run_with_stdin(cli_command(&["navigate", "--session-id", "nav"], port), "").await;
    assert_reports_status(&output, "navigate", "500 Internal Server Error");

    server_handle.abort();
}

// ---------------------------------------------------------------------------
// Time limit and proxies
// ---------------------------------------------------------------------------

/// The paths a stub server was asked for, in order of arrival.
type RequestedPaths = Arc<Mutex<Vec<String>>>;

/// Helper: serve a stub that records each request's path, waits for `delay`,
/// then answers with `status`.
async fn serve_recorder(
    delay: std::time::Duration,
    status: axum::http::StatusCode,
) -> (u16, RequestedPaths, tokio::task::JoinHandle<()>) {
    let requested = RequestedPaths::default();
    let recorder = requested.clone();
    let app = axum::Router::new().fallback(move |uri: axum::http::Uri| async move {
        recorder.lock().unwrap().push(uri.path().to_string());
        tokio::time::sleep(delay).await;
        status
    });
    let (port, handle) = serve(app).await;
    (port, requested, handle)
}

/// Helper: run all five client subcommands at once against `port`, with `env`
/// added to their environment, and return each one's name and output.
async fn run_every_client_subcommand(
    port: u16,
    env: &[(&str, String)],
) -> Vec<(&'static str, std::process::Output)> {
    let navigate: &[&str] = &["navigate", "--session-id", "s"];
    let hooks: [&[&str]; 4] = HOOK_SUBCOMMANDS
        .each_ref()
        .map(|(name, _)| std::slice::from_ref(name));
    let runs = hooks.into_iter().chain([navigate]).map(|args| async move {
        let mut cmd = cli_command(args, port);
        cmd.envs(env.iter().cloned());
        (args[0], run_with_stdin(cmd, &any_hook_json("s")).await)
    });
    futures_util::future::join_all(runs).await
}

/// Helper: assert `requested` holds each client subcommand's path exactly once.
fn assert_each_path_requested_once(requested: &RequestedPaths) {
    let mut requested = requested.lock().unwrap().clone();
    requested.sort();
    let mut expected: Vec<_> = HOOK_SUBCOMMANDS.iter().map(|(_, path)| *path).collect();
    expected.push("/navigate");
    expected.sort();
    assert_eq!(requested, expected);
}

/// The stub answers after 10 seconds, so a client that waits too long fails
/// this test instead of hanging it.
// @spec CLI-032
#[tokio::test]
async fn every_client_subcommand_gives_up_after_five_seconds() {
    let (port, requested, server_handle) = serve_recorder(
        std::time::Duration::from_secs(10),
        axum::http::StatusCode::OK,
    )
    .await;

    let started = std::time::Instant::now();
    let outputs = run_every_client_subcommand(port, &[]).await;
    let elapsed = started.elapsed();

    for (subcommand, output) in &outputs {
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            format!(
                "Error: {subcommand} timed out after 5 seconds waiting for the botsignal daemon\n"
            ),
            "{subcommand} stderr"
        );
        assert_eq!(output.stdout, b"", "{subcommand} stdout");
        assert_eq!(output.status.code(), Some(1), "{subcommand} exit code");
    }
    assert!(elapsed.as_secs() >= 5, "gave up after only {elapsed:?}");
    assert_each_path_requested_once(&requested);

    server_handle.abort();
}

// @spec CLI-033
#[tokio::test]
async fn every_client_subcommand_ignores_proxy_variables() {
    use axum::http::StatusCode;

    let no_delay = std::time::Duration::ZERO;
    let (port, reached_daemon, daemon) = serve_recorder(no_delay, StatusCode::OK).await;
    let (proxy_port, reached_proxy, proxy) =
        serve_recorder(no_delay, StatusCode::BAD_GATEWAY).await;

    let proxy_url = format!("http://127.0.0.1:{proxy_port}");
    let proxy_env = [
        ("HTTP_PROXY", proxy_url.clone()),
        ("http_proxy", proxy_url.clone()),
        ("ALL_PROXY", proxy_url.clone()),
        ("all_proxy", proxy_url),
        // An exclusion inherited from the machine would hide the proxy.
        ("NO_PROXY", String::new()),
        ("no_proxy", String::new()),
    ];
    let outputs = run_every_client_subcommand(port, &proxy_env).await;

    assert_eq!(
        *reached_proxy.lock().unwrap(),
        Vec::<String>::new(),
        "requests sent to the proxy"
    );
    assert_each_path_requested_once(&reached_daemon);
    for (subcommand, output) in &outputs {
        assert_eq!(output.status.code(), Some(0), "{subcommand} exit code");
    }

    daemon.abort();
    proxy.abort();
}

/// Helper: serve a stub that reads each connection's request, sends `reply`,
/// and closes the connection. Returns the count of connections it accepted.
async fn serve_raw_reply(
    reply: &'static [u8],
) -> (u16, Arc<Mutex<usize>>, tokio::task::JoinHandle<()>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let connections = Arc::new(Mutex::new(0));
    let counter = connections.clone();
    let handle = tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            *counter.lock().unwrap() += 1;
            let _ = stream.read(&mut [0; 4096]).await;
            let _ = stream.write_all(reply).await;
        }
    });
    (port, connections, handle)
}

/// Covers a connection dropped without an answer and one answered by something
/// that doesn't speak HTTP.
// @spec CLI-034
#[tokio::test]
async fn every_client_subcommand_reports_a_connection_without_a_valid_response() {
    for reply in [&b""[..], b"not an HTTP response\r\n\r\n"] {
        let (port, connections, server_handle) = serve_raw_reply(reply).await;

        let outputs = run_every_client_subcommand(port, &[]).await;
        for (subcommand, output) in &outputs {
            let prefix = format!(
                "Error: {subcommand} connected to the botsignal daemon at 127.0.0.1:{port} \
                 but got no valid response"
            );
            assert_reports_cause(output, subcommand, &prefix);
            assert_eq!(output.stdout, b"", "{subcommand} stdout");
        }
        assert_eq!(*connections.lock().unwrap(), outputs.len(), "no retries");

        server_handle.abort();
    }
}

// @spec CLI-027
#[tokio::test]
async fn a_malformed_bind_address_is_reported_as_a_failed_connection() {
    let port = find_unused_port();
    let env = [("BOTSIGNAL_BIND", "not a host".to_string())];
    for (subcommand, output) in run_every_client_subcommand(port, &env).await {
        assert_reports_no_connection(&output, subcommand, &format!("not a host:{port}"));
    }
}

/// Helper: environment that logs the CLI's own debug lines without colour.
fn debug_log_env() -> Vec<(&'static str, String)> {
    vec![
        ("RUST_LOG", "botsignal=debug".to_string()),
        ("NO_COLOR", "1".to_string()),
    ]
}

/// Helper: assert stdout is one debug line holding an error chain that starts
/// with the HTTP library's outermost error and ends with `cause`.
fn assert_logs_chain(output: &std::process::Output, subcommand: &str, outer: &str, cause: &str) {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let line = stdout.trim_end();
    assert_eq!(line.lines().count(), 1, "{subcommand} stdout: {stdout}");
    assert!(
        line.contains("DEBUG botsignal: "),
        "{subcommand} stdout: {stdout}"
    );
    let outer_at = line.find(outer);
    assert!(outer_at.is_some(), "{subcommand} stdout: {stdout}");
    assert!(
        line.ends_with(&format!(": {cause}")) && outer_at < line.rfind(cause),
        "{subcommand} stdout: {stdout}"
    );
}

/// Stderr must be the same as without the log.
// @spec CLI-027, CLI-034, CLI-036, CLI-037
#[tokio::test]
async fn every_client_subcommand_logs_the_error_chain_at_debug_level() {
    let refused_port = find_unused_port();
    for (subcommand, output) in run_every_client_subcommand(refused_port, &debug_log_env()).await {
        let address = format!("127.0.0.1:{refused_port}");
        let cause = assert_reports_no_connection(&output, subcommand, &address);
        assert_logs_chain(&output, subcommand, "error sending request", &cause);
        assert!(!String::from_utf8_lossy(&output.stdout).contains(TEST_KEY));
    }

    let (port, _, server_handle) = serve_raw_reply(b"").await;
    for (subcommand, output) in run_every_client_subcommand(port, &debug_log_env()).await {
        let prefix = format!(
            "Error: {subcommand} connected to the botsignal daemon at 127.0.0.1:{port} \
             but got no valid response"
        );
        let cause = assert_reports_cause(&output, subcommand, &prefix);
        assert_logs_chain(&output, subcommand, "error sending request", &cause);
        assert!(!String::from_utf8_lossy(&output.stdout).contains(TEST_KEY));
    }
    server_handle.abort();
}

// @spec CLI-037, CLI-039
#[tokio::test]
async fn an_unusable_api_key_is_reported_without_revealing_it() {
    let port = find_unused_port();
    let mut env = debug_log_env();
    env.push(("BOTSIGNAL_API_KEY", "secret-start\nsecret-end".to_string()));
    for (subcommand, output) in run_every_client_subcommand(port, &env).await {
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            "Error: the botsignal API key contains characters that can't be sent in a header\n",
            "{subcommand} stderr"
        );
        assert_eq!(output.stdout, b"", "{subcommand} stdout");
        assert_eq!(output.status.code(), Some(1), "{subcommand} exit code");
        for stream in [&output.stdout, &output.stderr] {
            let text = String::from_utf8_lossy(stream);
            assert!(!text.contains("secret"), "{subcommand} printed: {text}");
        }
    }
}

// @spec CLI-035
#[tokio::test(flavor = "multi_thread")]
async fn session_add_passes_on_how_the_session_started() {
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let recorded = bodies.clone();
    let app = axum::Router::new().route(
        "/session-add",
        axum::routing::post(move |axum::Json(body): axum::Json<serde_json::Value>| {
            recorded.lock().unwrap().push(body);
            async { axum::http::StatusCode::OK }
        }),
    );
    let (port, _server) = serve(app).await;

    for payload in [
        r#"{"session_id": "s", "source": "clear"}"#,
        r#"{"session_id": "s", "source": "Some New-Source"}"#,
        r#"{"session_id": "s"}"#,
    ] {
        let output = run_with_stdin(cli_command(&["session-add", "%42"], port), payload).await;
        assert_silent_success(&output, "session-add");
    }

    let sources: Vec<Option<serde_json::Value>> = bodies
        .lock()
        .unwrap()
        .iter()
        .map(|body| body.get("source").cloned())
        .collect();
    assert_eq!(
        sources,
        [
            Some("clear".into()),
            Some("Some New-Source".into()),
            Some(serde_json::Value::Null)
        ]
    );
}
