//! Stops a real `botsignal start` process with real signals.
#![cfg(unix)]

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use botsignal::daemon::report_failure;
use futures_util::StreamExt;

const API_KEY: &str = "shutdown-test-key";
const TIMEOUT: Duration = Duration::from_secs(10);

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
        use std::os::unix::fs::PermissionsExt;

        let config_dir = tempfile::tempdir().unwrap();
        let config = config_dir.path().join("settings.toml");
        std::fs::write(&config, format!("api_key = \"{API_KEY}\"\n")).unwrap();
        std::fs::set_permissions(&config, std::fs::Permissions::from_mode(0o600)).unwrap();

        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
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

        let daemon = Self {
            child,
            port,
            stderr,
            _config_dir: config_dir,
        };
        let deadline = Instant::now() + TIMEOUT;
        while TcpStream::connect(("127.0.0.1", port)).is_err() {
            assert!(Instant::now() < deadline, "daemon never started listening");
            std::thread::sleep(Duration::from_millis(1));
        }
        daemon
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
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let line = self
                .stderr
                .recv_timeout(left)
                .expect("daemon exited or went quiet without announcing a graceful shutdown");
            if line.contains("Shutting down gracefully") {
                return;
            }
        }
    }

    fn wait_for_exit(&mut self) -> ExitStatus {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            assert!(Instant::now() < deadline, "daemon did not exit");
            std::thread::sleep(Duration::from_millis(10));
        }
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
    conn.set_read_timeout(Some(TIMEOUT)).unwrap();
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
    let deadline = Instant::now() + TIMEOUT;
    while TcpStream::connect(("127.0.0.1", daemon.port)).is_ok() {
        assert!(
            Instant::now() < deadline,
            "daemon still accepts connections"
        );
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
