//! Stops a real `botsignal start` process with real signals.
//!
//! Nothing here has a deadline, since a busy machine can take any time to get
//! there: nextest stops a test that hangs.
#![cfg(unix)]

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use botsignal::daemon::{end_notifications, report_failure};
use botsignal::platform::Platform;
use futures_util::StreamExt;

const API_KEY: &str = "shutdown-test-key";

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

const TAKING_DOWN: &str = "Taking down notifications...";

/// A running daemon with its own config file, killed if the test panics.
struct Daemon {
    child: Child,
    port: u16,
    stderr: Receiver<String>,
    _config_dir: tempfile::TempDir,
}

impl Daemon {
    /// Start the daemon and return as soon as its port accepts a connection.
    fn start() -> Self {
        let port = free_port();
        let mut daemon = Self::spawn(0o600, port);
        while TcpStream::connect(("127.0.0.1", port)).is_err() {
            let exited = daemon.child.try_wait().unwrap();
            assert!(exited.is_none(), "daemon exited before listening");
            std::thread::sleep(Duration::from_millis(1));
        }
        daemon
    }

    /// Start the daemon with a config file of the given mode, on `port`.
    fn spawn(config_mode: u32, port: u16) -> Self {
        use std::os::unix::fs::PermissionsExt;

        let config_dir = tempfile::tempdir().unwrap();
        let config = config_dir.path().join("settings.toml");
        std::fs::write(&config, format!("api_key = \"{API_KEY}\"\n")).unwrap();
        std::fs::set_permissions(&config, std::fs::Permissions::from_mode(config_mode)).unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_botsignal"))
            .arg("start")
            .env("BOTSIGNAL_CONFIG", &config)
            .env("BOTSIGNAL_PORT", port.to_string())
            .env("BOTSIGNAL_BIND", "127.0.0.1")
            .env_remove("TMUX")
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("failed to spawn daemon");

        let (tx, stderr) = mpsc::channel();
        let pipe = child.stderr.take().unwrap();
        std::thread::spawn(move || {
            for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                let _ = tx.send(line);
            }
        });

        Self {
            child,
            port,
            stderr,
            _config_dir: config_dir,
        }
    }

    /// Wait for the daemon to exit, then return its status and every line it
    /// wrote to stderr that the test has not read yet.
    fn exit_and_rest_of_stderr(&mut self) -> (ExitStatus, Vec<String>) {
        let status = self.child.wait().unwrap();
        // The reader thread ends once the pipe closes with the process.
        let lines = self.stderr.iter().collect();
        (status, lines)
    }

    fn signal(&self, name: &str) {
        let status = Command::new("kill")
            .args([format!("-{name}"), self.child.id().to_string()])
            .status()
            .expect("failed to run kill");
        assert!(status.success(), "kill -{name} failed");
    }

    /// Wait until the daemon says on stderr that it is shutting down.
    fn wait_for_shutdown_notice(&self) {
        loop {
            let line = self
                .stderr
                .recv()
                .expect("daemon exited without announcing a graceful shutdown");
            if line.contains("Shutting down gracefully") {
                return;
            }
        }
    }

    fn wait_for_exit(&mut self) -> ExitStatus {
        self.child.wait().unwrap()
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Stop the daemon while a request is half-sent, then finish the request.
fn assert_signal_drains_in_flight_request(signal: &str) {
    let mut daemon = Daemon::start();
    let body = r#"{"session_id":"in-flight"}"#;

    let mut conn = TcpStream::connect(("127.0.0.1", daemon.port)).unwrap();
    write!(
        conn,
        "POST /session-add HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {API_KEY}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\nExpect: 100-continue\r\n\r\n",
        body.len()
    )
    .unwrap();

    // The server sends this once the handler starts reading the body, so the
    // request is known to be in flight before the signal goes out.
    let expected = b"HTTP/1.1 100 Continue\r\n\r\n";
    let mut interim = vec![0; expected.len()];
    conn.read_exact(&mut interim).unwrap();
    assert_eq!(interim, expected);

    daemon.signal(signal);
    daemon.wait_for_shutdown_notice();

    // The listener closes just after the notice is printed.
    while TcpStream::connect(("127.0.0.1", daemon.port)).is_ok() {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        daemon.child.try_wait().unwrap().is_none(),
        "daemon exited with a request in flight"
    );

    conn.write_all(body.as_bytes()).unwrap();
    let mut response = String::new();
    conn.read_to_string(&mut response).unwrap();
    assert!(
        response.starts_with("HTTP/1.1 200"),
        "in-flight request should complete, got: {response}"
    );
    assert_eq!(daemon.wait_for_exit().code(), Some(0));
}

// @spec DAEMON-013
#[test]
fn sigint_completes_in_flight_request_and_exits_zero() {
    assert_signal_drains_in_flight_request("INT");
}

// @spec DAEMON-014
#[test]
fn sigterm_completes_in_flight_request_and_exits_zero() {
    assert_signal_drains_in_flight_request("TERM");
}

// @spec DAEMON-017
#[test]
fn stop_signal_sent_as_soon_as_port_opens_is_graceful() {
    for signal in ["INT", "TERM"] {
        let mut daemon = Daemon::start();
        daemon.signal(signal);
        assert_eq!(daemon.wait_for_exit().code(), Some(0), "SIG{signal}");
    }
}

// @spec DAEMON-018
#[tokio::test]
async fn open_websocket_does_not_delay_exit() {
    let mut daemon = Daemon::start();
    let url = format!("ws://127.0.0.1:{}/ws?token={API_KEY}", daemon.port);
    let (mut socket, _) = tokio_tungstenite::connect_async(url).await.unwrap();
    socket.next().await.expect("snapshot frame").unwrap();

    daemon.signal("INT");

    // `socket` stays open until after the daemon has gone.
    assert_eq!(daemon.wait_for_exit().code(), Some(0));
    drop(socket);
}

// @spec DAEMON-015, DAEMON-016
#[test]
fn failure_is_printed_and_becomes_a_nonzero_status() {
    let mut stderr = Vec::new();
    let result: Result<(), i32> =
        report_failure("server stopped", Err(io::Error::other("boom")), &mut stderr);

    assert_eq!(result, Err(1));
    assert_eq!(
        String::from_utf8(stderr).unwrap(),
        "Error: server stopped: boom\n"
    );
}

// @spec DAEMON-015, DAEMON-016
#[test]
fn success_passes_through_silently() {
    let mut stderr = Vec::new();

    assert_eq!(report_failure("unused", Ok(7), &mut stderr), Ok(7));
    assert!(stderr.is_empty());
}

// @spec DAEMON-019, DAEMON-021
#[test]
fn a_stop_signal_takes_notifications_down_after_the_drain() {
    for signal in ["INT", "TERM"] {
        let mut daemon = Daemon::start();
        daemon.signal(signal);
        daemon.wait_for_shutdown_notice();
        let (status, rest) = daemon.exit_and_rest_of_stderr();
        assert_eq!(status.code(), Some(0), "SIG{signal}");
        assert!(
            rest.iter().any(|l| l == TAKING_DOWN),
            "SIG{signal}: no {TAKING_DOWN:?} after the shutdown notice in {rest:?}"
        );
    }
}

// @spec DAEMON-020, DAEMON-021
#[test]
fn an_open_config_file_takes_notifications_down_before_exiting() {
    let mut daemon = Daemon::spawn(0o644, free_port());
    let (status, lines) = daemon.exit_and_rest_of_stderr();
    assert_eq!(status.code(), Some(1));
    assert!(
        lines.iter().any(|l| l == TAKING_DOWN),
        "no {TAKING_DOWN:?} in {lines:?}"
    );
}

// @spec DAEMON-020, DAEMON-021
#[test]
fn a_failed_bind_takes_notifications_down_before_exiting() {
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    let mut daemon = Daemon::spawn(0o600, port);
    let (status, lines) = daemon.exit_and_rest_of_stderr();
    drop(taken);
    assert_eq!(status.code(), Some(1));
    assert!(
        lines.iter().any(|l| l.starts_with("Error: could not bind")),
        "bind should have failed: {lines:?}"
    );
    assert!(
        lines.iter().any(|l| l == TAKING_DOWN),
        "no {TAKING_DOWN:?} in {lines:?}"
    );
}

/// Records the announcement and the call in one log, to check their order.
struct RecordingPlatform {
    log: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

impl Platform for RecordingPlatform {
    fn check_prerequisites(&self) {}
    fn send_notification(
        &self,
        _: &str,
        _: Option<&str>,
        _: &str,
        _: &str,
        _: Option<&str>,
        _: &str,
        _: Option<&str>,
        _: &str,
    ) {
    }
    fn run_poll_loop(&self) {}
    fn navigate_to_pane(&self, _: &str, _: &str) -> Result<(), io::Error> {
        Ok(())
    }
    fn should_suppress_notification(&self, _: Option<&str>, _: &str) -> bool {
        false
    }
    fn dismiss_notification(&self, _: &str) {}
    fn has_pending_notification(&self, _: &str, _: &str) -> bool {
        false
    }
    fn end_notifications(&self) {
        self.log.lock().unwrap().push("end_notifications".into());
    }
}

struct LogWriter(std::sync::Arc<std::sync::Mutex<Vec<String>>>);

impl Write for LogWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0
            .lock()
            .unwrap()
            .push(String::from_utf8_lossy(buf).into_owned());
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

// @spec DAEMON-021
#[test]
fn ending_notifications_announces_then_calls_the_platform() {
    let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let platform = RecordingPlatform { log: log.clone() };
    end_notifications(&platform, &mut LogWriter(log.clone()));
    assert_eq!(
        log.lock().unwrap().concat(),
        format!("{TAKING_DOWN}\nend_notifications")
    );
}
