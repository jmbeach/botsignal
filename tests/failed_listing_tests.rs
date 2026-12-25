//! The real binary when macOS refuses to list processes. `sandbox-exec` denies it
//! that one permission, so the listing fails inside sysinfo itself.
#![cfg(target_os = "macos")]

use std::net::TcpStream;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

const API_KEY: &str = "failed-listing-test-key";

/// The botsignal binary, unable to list processes, with its files under `home`.
fn botsignal_without_a_process_table(home: &Path) -> Command {
    let sandboxed = |program: &str| {
        let mut cmd = Command::new("/usr/bin/sandbox-exec");
        cmd.args([
            "-p",
            "(version 1)(allow default)(deny process-info-listpids)",
            program,
        ]);
        cmd
    };
    let probe = sandboxed("/usr/bin/true").output().unwrap();
    assert!(
        probe.status.success(),
        "sandbox-exec could not apply its sandbox. Sandboxes do not nest, so run this \
         test outside a sandbox (Claude Code runs commands in one by default). It said: {}",
        String::from_utf8_lossy(&probe.stderr)
    );

    let mut cmd = sandboxed(env!("CARGO_BIN_EXE_botsignal"));
    cmd.env("HOME", home)
        .env("BOTSIGNAL_CONFIG", home.join("settings.toml"))
        .env("BOTSIGNAL_BIND", "127.0.0.1")
        .env_remove("RUST_LOG")
        .env_remove("TMUX")
        .env("NO_COLOR", "1");
    cmd
}

/// Pins discovery's decision that a failed listing is distinguishable from one
/// without Claude processes (DISC-030, DISC-031).
// @spec CLI-035
#[test]
fn debug_command_reports_a_failed_listing() {
    let home = tempfile::tempdir().unwrap();
    let output = botsignal_without_a_process_table(home.path())
        .args(["debug", "get-claude-processes"])
        .output()
        .unwrap();

    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "Error: could not read the process table\n"
    );
    assert_eq!(output.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.is_empty(), "printed to stdout: {stdout}");
}

/// Pins the daemon's reliance on discovery returning an empty result. With logs
/// off, only a message that `RUST_LOG` cannot hide gets through.
// @spec DAEMON-001, DISC-033, DISC-034
#[tokio::test]
async fn daemon_starts_empty_and_says_so_after_a_failed_listing() {
    let home = tempfile::tempdir().unwrap();
    let config = home.path().join("settings.toml");
    std::fs::write(&config, format!("api_key = \"{API_KEY}\"\n")).unwrap();
    std::fs::set_permissions(&config, std::fs::Permissions::from_mode(0o600)).unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let mut daemon = botsignal_without_a_process_table(home.path())
        .arg("start")
        .env("BOTSIGNAL_PORT", port.to_string())
        .env("RUST_LOG", "off")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut exited = None;
    while exited.is_none() && TcpStream::connect(("127.0.0.1", port)).is_err() {
        exited = daemon.try_wait().unwrap();
        std::thread::sleep(Duration::from_millis(1));
    }

    let status = reqwest::Client::new()
        .get(format!("http://127.0.0.1:{port}/status"))
        .bearer_auth(API_KEY)
        .send()
        .await;
    let _ = daemon.kill();
    let output = daemon.wait_with_output().unwrap();
    assert!(exited.is_none(), "daemon exited before listening");

    let status: serde_json::Value = status.unwrap().json().await.unwrap();
    assert_eq!(status["claudes"], serde_json::json!([]));
    let stderr = String::from_utf8_lossy(&output.stderr);
    let reports: Vec<&str> = stderr
        .lines()
        .filter(|l| {
            l.contains("process table could not be read")
                && l.contains("sessions already running will not be listed")
                && l.contains("SessionStart")
        })
        .collect();
    assert_eq!(reports.len(), 1, "startup's report in stderr: {stderr}");
}
