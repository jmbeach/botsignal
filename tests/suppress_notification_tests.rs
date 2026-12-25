// Tests for notification suppression logic.
//
// After the Platform refactor, should_suppress_notification is internal to each
// Platform implementation. These tests now verify the behavior through the
// Platform trait interface using mock platforms.

use botsignal::platform::Platform;

// ---------------------------------------------------------------------------
// NoopPlatform never suppresses
// ---------------------------------------------------------------------------

// @spec PLAT-005
#[test]
fn noop_platform_never_suppresses() {
    let platform = botsignal::platform::NoopPlatform;
    let result = platform.should_suppress_notification(Some("%42"), "Ghostty");
    assert!(
        !result,
        "NoopPlatform::should_suppress_notification should always return false"
    );
}

// @spec PLAT-005
#[test]
fn noop_platform_never_suppresses_without_pane() {
    let platform = botsignal::platform::NoopPlatform;
    let result = platform.should_suppress_notification(None, "Terminal");
    assert!(
        !result,
        "NoopPlatform::should_suppress_notification should return false for non-tmux sessions"
    );
}

// @spec PLAT-005
#[test]
fn noop_platform_never_has_a_pending_notification() {
    let platform = botsignal::platform::NoopPlatform;
    platform.send_notification("t", None, "m", "s1", None, "Terminal", None, "idle");
    assert!(!platform.has_pending_notification("s1", "idle"));
}

// @spec PLAT-005
#[test]
fn noop_platform_dismisses_without_effect() {
    let platform = botsignal::platform::NoopPlatform;
    platform.dismiss_notification("s1");
    assert!(!platform.has_pending_notification("s1", "idle"));
}

// ---------------------------------------------------------------------------
// MockPlatform with configurable suppression
// ---------------------------------------------------------------------------

struct SuppressingPlatform;

impl Platform for SuppressingPlatform {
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
    fn dismiss_notification(&self, _: &str) {}
    fn has_pending_notification(&self, _: &str, _: &str) -> bool {
        false
    }
    fn run_poll_loop(&self) {}
    fn navigate_to_pane(&self, _: &str, _: &str) -> Result<(), std::io::Error> {
        Ok(())
    }
    fn should_suppress_notification(&self, _tmux_pane: Option<&str>, _terminal_app: &str) -> bool {
        true
    }
}

#[test]
fn suppressing_platform_returns_true() {
    let platform = SuppressingPlatform;
    let result = platform.should_suppress_notification(Some("%42"), "Ghostty");
    assert!(result, "SuppressingPlatform should return true");
}

#[test]
fn suppressing_platform_returns_true_without_pane() {
    let platform = SuppressingPlatform;
    let result = platform.should_suppress_notification(None, "Terminal");
    assert!(
        result,
        "SuppressingPlatform should return true even without pane"
    );
}
