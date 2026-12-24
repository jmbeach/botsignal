//! Stop signals and failure reporting for `botsignal start`.

use std::io::{self, Write};

#[cfg(unix)]
use tokio::signal::unix::{Signal, SignalKind, signal};

/// Installed handlers for the signals that stop the daemon.
///
/// Once installed, these signals no longer kill the process by default.
pub struct StopSignals {
    #[cfg(unix)]
    interrupt: Signal,
    #[cfg(unix)]
    terminate: Signal,
    #[cfg(not(unix))]
    ctrl_c: tokio::signal::windows::CtrlC,
}

impl StopSignals {
    #[cfg(unix)]
    pub fn install() -> io::Result<Self> {
        Ok(Self {
            interrupt: signal(SignalKind::interrupt())?,
            terminate: signal(SignalKind::terminate())?,
        })
    }

    #[cfg(not(unix))]
    pub fn install() -> io::Result<Self> {
        Ok(Self {
            ctrl_c: tokio::signal::windows::ctrl_c()?,
        })
    }

    /// Wait for the first stop signal and announce the shutdown on stderr.
    // @spec DAEMON-013, DAEMON-014
    pub async fn received(mut self) {
        #[cfg(unix)]
        tokio::select! {
            _ = self.interrupt.recv() => {}
            _ = self.terminate.recv() => {}
        }
        #[cfg(not(unix))]
        self.ctrl_c.recv().await;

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
