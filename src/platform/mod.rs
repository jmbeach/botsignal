// @spec PLAT-001, PLAT-002
pub trait Platform: Send + Sync + 'static {
    fn check_prerequisites(&self);
    // Each argument is a distinct field of the one notification being sent, and
    // the list is the trait contract given in platform-design.md. Bundling them
    // into a struct would be a design change to that contract.
    #[allow(clippy::too_many_arguments)]
    fn send_notification(
        &self,
        title: &str,
        subtitle: Option<&str>,
        message: &str,
        session_id: &str,
        pane_id: Option<&str>,
        terminal_app: &str,
        sound: Option<&str>,
        state: &str,
    );
    fn run_poll_loop(&self);
    /// Activate the terminal and focus the pane. An implementation that cannot
    /// navigate returns an error of kind `Unsupported`; any other error means
    /// the attempt failed.
    fn navigate_to_pane(&self, app_name: &str, pane_id: &str) -> Result<(), std::io::Error>;
    fn should_suppress_notification(&self, tmux_pane: Option<&str>, terminal_app: &str) -> bool;
    fn dismiss_notification(&self, session_id: &str);
    /// Dismiss as `dismiss_notification` does, unless a send for the session
    /// began at or after `before`. A send that began earlier and is still
    /// under way is taken down once it has handed its notification to the OS.
    /// The default keeps no send times, dismisses unconditionally, and cannot
    /// cover a send under way.
    fn dismiss_notification_sent_before(&self, session_id: &str, before: std::time::Instant) {
        let _ = before;
        self.dismiss_notification(session_id);
    }
    fn has_pending_notification(&self, session_id: &str, state: &str) -> bool;
    /// Called once as the daemon exits: take down every notification being
    /// tracked, release what is held for them, and send nothing afterwards.
    /// The default does nothing, for implementations that hold none.
    // @spec PLAT-011
    fn end_notifications(&self) {}
}

pub struct NoopPlatform;

impl NoopPlatform {
    pub fn new(_command_runner: impl crate::tmux::CommandRunner + 'static) -> Self {
        Self
    }
}

/// The startup warning for an unsupported OS, or `None` on macOS.
///
/// Takes the OS name (as in `std::env::consts::OS`) rather than using `cfg` so
/// both outcomes are testable on any host.
// @spec PLAT-005, PLAT-010
pub fn unsupported_platform_warning(target_os: &str) -> Option<String> {
    if target_os == "macos" {
        return None;
    }
    Some(format!(
        "Warning: desktop notifications and click-to-focus are unavailable on this platform \
         ({target_os}); macOS is the only supported platform. Session tracking and the API \
         still work."
    ))
}

// @spec PLAT-005
impl Platform for NoopPlatform {
    // @spec PLAT-007, PLAT-010
    fn check_prerequisites(&self) {
        // stderr rather than `tracing`, so RUST_LOG cannot hide it.
        if let Some(warning) = unsupported_platform_warning(std::env::consts::OS) {
            eprintln!("{warning}");
        }
    }

    fn send_notification(
        &self,
        _title: &str,
        _subtitle: Option<&str>,
        _message: &str,
        _session_id: &str,
        _pane_id: Option<&str>,
        _terminal_app: &str,
        _sound: Option<&str>,
        _state: &str,
    ) {
    }

    fn run_poll_loop(&self) {}

    // @spec PLAT-012
    fn navigate_to_pane(&self, _app_name: &str, _pane_id: &str) -> Result<(), std::io::Error> {
        // Worded to be true in a macOS test as well as on an unsupported OS.
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "this daemon cannot focus terminal panes; that works only on macOS",
        ))
    }

    fn should_suppress_notification(&self, _tmux_pane: Option<&str>, _terminal_app: &str) -> bool {
        false
    }

    fn dismiss_notification(&self, _session_id: &str) {}

    fn dismiss_notification_sent_before(&self, _session_id: &str, _before: std::time::Instant) {}

    fn has_pending_notification(&self, _session_id: &str, _state: &str) -> bool {
        false
    }
    fn end_notifications(&self) {}
}

#[cfg(target_os = "macos")]
pub mod macos;

// @spec PLAT-003
#[cfg(target_os = "macos")]
pub use macos::MacPlatform as DefaultPlatform;

#[cfg(not(target_os = "macos"))]
pub type DefaultPlatform = NoopPlatform;
