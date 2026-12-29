//! Stop signals and failure reporting for `botsignal start`.

use std::io::{self, Write};

use tokio::signal::unix::{Signal, SignalKind, signal};

use crate::platform::Platform;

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
