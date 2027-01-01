//! Stop signals and failure reporting for `botsignal start`.

use std::io::{self, Write};
use std::net::SocketAddr;
use std::time::Duration;

use tokio::net::TcpListener;
use tokio::signal::unix::{Signal, SignalKind, signal};
use tokio::sync::oneshot;

use crate::event_stream::end_streams_after;
use crate::models::AppState;
use crate::platform::Platform;

/// How long unfinished requests may hold up the exit after a stop signal.
const DRAIN_LIMIT: Duration = Duration::from_secs(5);

/// Installed handlers for the signals that stop the daemon.
///
/// Once installed, these signals no longer kill the process by default.
pub struct StopSignals {
    interrupt: Signal,
    terminate: Signal,
}

impl StopSignals {
    pub fn install() -> io::Result<Self> {
        Ok(Self {
            interrupt: signal(SignalKind::interrupt())?,
            terminate: signal(SignalKind::terminate())?,
        })
    }

    /// Wait for the first stop signal and announce the shutdown on stderr.
    // @spec DAEMON-013, DAEMON-014
    pub async fn received(mut self) {
        tokio::select! {
            _ = self.interrupt.recv() => {}
            _ = self.terminate.recv() => {}
        }

        eprintln!("Shutting down gracefully...");
    }
}

/// Warn on `stderr` when other machines may be able to reach `address`, the one
/// the listener is bound to.
// @spec DAEMON-024
pub fn warn_if_exposed(address: SocketAddr, stderr: &mut impl Write) {
    // An IPv4 loopback address can also arrive written as an IPv6 one.
    let ip = address.ip().to_canonical();
    if ip.is_loopback() {
        return;
    }
    // Nowhere left to report a failure to write to stderr.
    let _ = writeln!(
        stderr,
        "Warning: {ip} is not a loopback address, so other machines may be able to reach \
         botsignal. The API key and your session transcripts are sent unencrypted."
    );
}

/// Serve `app` until `stop` completes, then end the event streams in `state` and
/// wait for unfinished requests, for at most `DRAIN_LIMIT`.
// @spec DAEMON-013, DAEMON-018, DAEMON-022
pub async fn serve_until(
    stop: impl Future<Output = ()> + Send + 'static,
    listener: TcpListener,
    app: axum::Router,
    state: AppState,
) -> io::Result<()> {
    let (draining, drain_started) = oneshot::channel();
    let stop = async move {
        end_streams_after(state, stop).await;
        // Nobody is listening if the server has already failed.
        let _ = draining.send(());
    };
    let limit_passed = async {
        match drain_started.await {
            Ok(()) => tokio::time::sleep(DRAIN_LIMIT).await,
            // Dropped without stopping: the server failed, and reports it.
            Err(_) => std::future::pending().await,
        }
    };
    let served = axum::serve(listener, app).with_graceful_shutdown(stop);

    tokio::select! {
        biased;
        served = served.into_future() => served,
        () = limit_passed => {
            eprintln!(
                "Warning: gave up on requests still unfinished after {} seconds",
                DRAIN_LIMIT.as_secs()
            );
            Ok(())
        }
    }
}

/// Pass a success through; turn an error into a message on `stderr` and the
/// status the process should exit with.
// @spec DAEMON-015, DAEMON-016
pub fn report_failure<T>(
    what: &str,
    result: io::Result<T>,
    stderr: &mut impl Write,
) -> Result<T, i32> {
    result.map_err(|e| {
        // Nowhere left to report a failure to write to stderr.
        let _ = writeln!(stderr, "Error: {what}: {e}");
        1
    })
}

/// Announce on `stderr`, then have the platform take down its notifications,
/// so none of the `alerter` processes it started outlives the daemon.
// @spec DAEMON-021
pub fn end_notifications(platform: &dyn Platform, stderr: &mut impl Write) {
    // Nowhere left to report a failure to write to stderr.
    let _ = writeln!(stderr, "Taking down notifications...");
    platform.end_notifications();
}
