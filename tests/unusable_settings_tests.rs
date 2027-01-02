//! What the real binary does with a settings file it can't use: commands that
//! need the stored API key stop and leave the file alone, and a bad branch
//! pattern only costs the pattern.
#![cfg(unix)]

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const BROKEN: &str = "api_key = \"mine\"\nport = 9000\nbranch_pattern = \"git:\\((x)\\)\"\n";

fn settings_file(dir: &tempfile::TempDir, content: &str) -> PathBuf {
    let path = dir.path().join("settings.toml");
    std::fs::write(&path, content).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    path
}

/// The binary with `config` as its settings file, aimed at a free port.
fn botsignal(subcommand: &str, config: &Path) -> Command {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut command = Command::new(env!("CARGO_BIN_EXE_botsignal"));
    command
        .arg(subcommand)
        .env("BOTSIGNAL_CONFIG", config)
        .env("BOTSIGNAL_PORT", port.to_string())
        .env("BOTSIGNAL_BIND", "127.0.0.1")
        .env_remove("BOTSIGNAL_API_KEY")
        .env_remove("RUST_LOG")
        .env_remove("TMUX")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

fn run(mut command: Command) -> Output {
    let mut child = command.spawn().unwrap();
    // A command that stops before reading its input closes the pipe first.
    let _ = child
        .stdin
        .take()
        .unwrap()
        .write_all(br#"{"session_id":"s","hook_event_name":"Stop"}"#);
    child.wait_with_output().unwrap()
}

/// Start the daemon and return what it said on stderr up to announcing its
/// address, when it is killed, or until it exits by itself with a status code.
fn start_until_listening(config: &Path) -> (String, Option<i32>) {
    let mut daemon = botsignal("start", config).spawn().unwrap();
    let mut said = String::new();
    for line in BufReader::new(daemon.stderr.take().unwrap()).lines() {
        said += &line.unwrap();
        said.push('\n');
        if said.contains("botsignal listening on") {
            daemon.kill().unwrap();
            break;
        }
    }
    (said, daemon.wait().unwrap().code())
}

// @spec AUTH-025, AUTH-026
#[test]
fn commands_that_need_the_key_stop_and_leave_the_file_alone() {
    for subcommand in [
        "keygen",
        "session-add",
        "session-remove",
        "notify",
        "state-active",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let config = settings_file(&dir, BROKEN);

        let output = run(botsignal(subcommand, &config));

        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{subcommand}: {stderr}");
        assert!(
            stderr
                .lines()
                .any(|l| l.starts_with("Error: ") && l.contains("settings.toml")),
            "{subcommand}: {stderr}"
        );
        assert!(output.stdout.is_empty(), "{subcommand} printed a key");
        assert_eq!(
            std::fs::read_to_string(&config).unwrap(),
            BROKEN,
            "{subcommand}"
        );
    }
}

// @spec AUTH-025, AUTH-026, DAEMON-020, DAEMON-021
#[test]
fn the_daemon_stops_before_serving_and_leaves_the_file_alone() {
    let dir = tempfile::tempdir().unwrap();
    let config = settings_file(&dir, BROKEN);

    let (said, code) = start_until_listening(&config);

    assert_eq!(code, Some(1), "{said}");
    assert!(
        said.lines()
            .any(|l| l.starts_with("Error: ") && l.contains("settings.toml")),
        "{said}"
    );
    assert!(
        said.lines().any(|l| l == "Taking down notifications..."),
        "{said}"
    );
    assert_eq!(std::fs::read_to_string(&config).unwrap(), BROKEN);
}

// @spec AUTH-019
#[test]
fn a_key_from_the_environment_does_not_need_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let config = settings_file(&dir, BROKEN);
    let mut command = botsignal("session-remove", &config);
    command.env("BOTSIGNAL_API_KEY", "from-env");

    let output = run(command);

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("could not connect"), "{stderr}");
    assert_eq!(std::fs::read_to_string(&config).unwrap(), BROKEN);
}

// @spec PANE-027
#[test]
fn the_daemon_warns_about_an_unusable_branch_pattern_and_still_starts() {
    for (pattern, problem) in [("(", "unclosed group"), ("main", "capture group")] {
        let dir = tempfile::tempdir().unwrap();
        let config = settings_file(
            &dir,
            &format!("api_key = \"mine\"\nbranch_pattern = '{pattern}'\n"),
        );

        let (said, _) = start_until_listening(&config);

        assert!(said.contains("botsignal listening on"), "{said}");
        assert!(said.contains("branch_pattern"), "{said}");
        assert!(said.contains(problem), "{said}");
    }
}
