pub trait Platform: Send + Sync + 'static {
    fn check_prerequisites(&self);
    fn send_notification(
        &self,
        title: &str,
        subtitle: Option<&str>,
        message: &str,
        session_id: &str,
        pane_id: Option<&str>,
        terminal_app: &str,
    );
    fn run_poll_loop(&self);
    fn navigate_to_pane(&self, app_name: &str, pane_id: &str) -> Result<(), std::io::Error>;
    fn should_suppress_notification(
        &self,
        tmux_pane: Option<&str>,
        terminal_app: &str,
    ) -> bool;
    fn resolve_process_cwd(&self, pid: u32) -> Option<String>;
}

pub struct NoopPlatform;

impl NoopPlatform {
    pub fn new(_command_runner: impl crate::tmux::CommandRunner + 'static) -> Self {
        Self
    }
}

impl Platform for NoopPlatform {
    fn check_prerequisites(&self) {}

    fn send_notification(
        &self,
        _title: &str,
        _subtitle: Option<&str>,
        _message: &str,
        _session_id: &str,
        _pane_id: Option<&str>,
        _terminal_app: &str,
    ) {
    }

    fn run_poll_loop(&self) {}

    fn navigate_to_pane(&self, _app_name: &str, _pane_id: &str) -> Result<(), std::io::Error> {
        Ok(())
    }

    fn should_suppress_notification(
        &self,
        _tmux_pane: Option<&str>,
        _terminal_app: &str,
    ) -> bool {
        false
    }

    fn resolve_process_cwd(&self, _pid: u32) -> Option<String> {
        None
    }
}

#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "linux")]
pub mod linux;

#[cfg(target_os = "macos")]
pub use macos::MacPlatform as DefaultPlatform;

#[cfg(target_os = "linux")]
pub use linux::LinuxPlatform as DefaultPlatform;

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub type DefaultPlatform = NoopPlatform;
