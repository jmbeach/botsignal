// Tests for cla-y4tv: Platform trait exists with required methods
//
// These tests will FAIL until:
//   - `botsignal::platform` module is created (src/platform/mod.rs)
//   - The `Platform` trait is defined with the required methods
//   - `NoopPlatform` is defined and implements `Platform`
//   - `pub mod platform;` is added to src/lib.rs

use botsignal::platform::{NoopPlatform, Platform};
use std::sync::Arc;

// ---------------------------------------------------------------------------
// Verify the Platform trait is object-safe by constructing an Arc<dyn Platform>
// from NoopPlatform.
// ---------------------------------------------------------------------------

// @spec PLAT-002
#[test]
fn platform_trait_is_object_safe_and_noop_platform_can_be_used_as_dyn_platform() {
    // This will fail to compile until `botsignal::platform` exists and
    // `Platform` is an object-safe trait.
    let platform: Arc<dyn Platform> = Arc::new(NoopPlatform);
    // Just confirming we can hold it — no panic expected.
    drop(platform);
}

// ---------------------------------------------------------------------------
// check_prerequisites: must not panic. Silent on macOS; elsewhere it warns
// (see unsupported_platform_warning_tests.rs).
// ---------------------------------------------------------------------------

// @spec PLAT-005
#[test]
fn noop_platform_check_prerequisites_does_not_panic() {
    let platform = NoopPlatform;
    platform.check_prerequisites();
}

// ---------------------------------------------------------------------------
// send_notification: NoopPlatform must accept all arguments and do nothing.
// ---------------------------------------------------------------------------

// @spec PLAT-005
#[test]
fn noop_platform_send_notification_does_not_panic() {
    let platform = NoopPlatform;
    platform.send_notification(
        "Claude needs attention",
        Some("Session abc123"),
        "Claude has a question for you",
        "abc123",
        Some("%42"),
        "Ghostty",
        None,
        "idle",
    );
}

// @spec PLAT-005
#[test]
fn noop_platform_send_notification_with_no_subtitle_does_not_panic() {
    let platform = NoopPlatform;
    platform.send_notification(
        "Task complete",
        None,
        "Claude finished the task",
        "abc123",
        None,
        "Ghostty",
        None,
        "idle",
    );
}

// ---------------------------------------------------------------------------
// run_poll_loop: NoopPlatform must return immediately (not block).
// ---------------------------------------------------------------------------

// @spec PLAT-005
#[test]
fn noop_platform_run_poll_loop_returns_immediately() {
    let platform = NoopPlatform;
    // If this blocks forever the test will hang. The no-op implementation
    // must return without doing any real polling.
    platform.run_poll_loop();
}

// ---------------------------------------------------------------------------
// navigate_to_pane: NoopPlatform must say that it cannot navigate.
// ---------------------------------------------------------------------------

// @spec PLAT-005, PLAT-012
#[test]
fn noop_platform_navigate_to_pane_says_it_cannot_navigate() {
    let platform = NoopPlatform;
    let error = platform.navigate_to_pane("Ghostty", "%42").unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::Unsupported);

    let text = error.to_string();
    assert!(text.contains("cannot focus terminal panes"), "{text}");
    assert!(text.contains("only on macOS"), "{text}");
}

// ---------------------------------------------------------------------------
// should_suppress_notification: NoopPlatform must return false (never suppress).
// ---------------------------------------------------------------------------

// @spec PLAT-005
#[test]
fn noop_platform_should_suppress_notification_returns_false_with_tmux_pane() {
    let platform = NoopPlatform;
    let result = platform.should_suppress_notification(Some("%42"), "Ghostty");
    assert!(
        !result,
        "NoopPlatform::should_suppress_notification should return false (no-op), got true"
    );
}

// @spec PLAT-005
#[test]
fn noop_platform_should_suppress_notification_returns_false_without_tmux_pane() {
    let platform = NoopPlatform;
    let result = platform.should_suppress_notification(None, "Ghostty");
    assert!(
        !result,
        "NoopPlatform::should_suppress_notification should return false (no-op) when no pane is provided, got true"
    );
}

// ---------------------------------------------------------------------------
// Trait bound verification: Platform must be Send + Sync + 'static so it can
// be held in Arc and shared across threads.
// ---------------------------------------------------------------------------

fn assert_platform_send_sync_static<T: Platform + Send + Sync + 'static>(_: &T) {}

// @spec PLAT-002
#[test]
fn noop_platform_satisfies_send_sync_static_bounds() {
    let platform = NoopPlatform;
    assert_platform_send_sync_static(&platform);
}

// @spec PLAT-005
#[test]
fn noop_platform_end_notifications_does_nothing() {
    let platform = NoopPlatform;
    platform.end_notifications();
    platform.end_notifications();
    assert!(!platform.has_pending_notification("abc123", "idle"));
}

/// Implements only the methods without a default.
struct BarePlatform;

impl Platform for BarePlatform {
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
    fn navigate_to_pane(&self, _: &str, _: &str) -> Result<(), std::io::Error> {
        Ok(())
    }
    fn should_suppress_notification(&self, _: Option<&str>, _: &str) -> bool {
        false
    }
    fn dismiss_notification(&self, _: &str) {}
    fn has_pending_notification(&self, _: &str, _: &str) -> bool {
        false
    }
}

// @spec PLAT-011
#[test]
fn end_notifications_has_a_default_that_does_nothing() {
    BarePlatform.end_notifications();
}
