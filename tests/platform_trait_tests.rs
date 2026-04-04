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

#[test]
fn platform_trait_is_object_safe_and_noop_platform_can_be_used_as_dyn_platform() {
    // This will fail to compile until `botsignal::platform` exists and
    // `Platform` is an object-safe trait.
    let platform: Arc<dyn Platform> = Arc::new(NoopPlatform);
    // Just confirming we can hold it — no panic expected.
    drop(platform);
}

// ---------------------------------------------------------------------------
// check_prerequisites: NoopPlatform must implement it as a no-op (no panic).
// ---------------------------------------------------------------------------

#[test]
fn noop_platform_check_prerequisites_does_not_panic() {
    let platform = NoopPlatform;
    // Must not panic. The no-op implementation simply returns.
    platform.check_prerequisites();
}

// ---------------------------------------------------------------------------
// send_notification: NoopPlatform must accept all arguments and do nothing.
// ---------------------------------------------------------------------------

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
    );
}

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
    );
}

// ---------------------------------------------------------------------------
// run_poll_loop: NoopPlatform must return immediately (not block).
// ---------------------------------------------------------------------------

#[test]
fn noop_platform_run_poll_loop_returns_immediately() {
    let platform = NoopPlatform;
    // If this blocks forever the test will hang. The no-op implementation
    // must return without doing any real polling.
    platform.run_poll_loop();
}

// ---------------------------------------------------------------------------
// navigate_to_pane: NoopPlatform must return Ok(()).
// ---------------------------------------------------------------------------

#[test]
fn noop_platform_navigate_to_pane_returns_ok() {
    let platform = NoopPlatform;
    let result = platform.navigate_to_pane("Ghostty", "%42");
    assert!(
        result.is_ok(),
        "NoopPlatform::navigate_to_pane should return Ok(()), got: {:?}",
        result
    );
}

// ---------------------------------------------------------------------------
// should_suppress_notification: NoopPlatform must return false (never suppress).
// ---------------------------------------------------------------------------

#[test]
fn noop_platform_should_suppress_notification_returns_false_with_tmux_pane() {
    let platform = NoopPlatform;
    let result = platform.should_suppress_notification(Some("%42"), "Ghostty");
    assert!(
        !result,
        "NoopPlatform::should_suppress_notification should return false (no-op), got true"
    );
}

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

#[test]
fn noop_platform_satisfies_send_sync_static_bounds() {
    let platform = NoopPlatform;
    assert_platform_send_sync_static(&platform);
}

// ---------------------------------------------------------------------------
// resolve_process_cwd — NoopPlatform returns None
//
// This test FAILS until `resolve_process_cwd(&self, pid: u32) -> Option<String>`
// is added to the Platform trait and implemented on NoopPlatform as `None`.
// ---------------------------------------------------------------------------

#[test]
fn noop_platform_resolve_process_cwd_returns_none() {
    let platform = NoopPlatform;
    // NoopPlatform cannot resolve any CWD; it must always return None.
    let result = platform.resolve_process_cwd(12345);
    assert!(
        result.is_none(),
        "NoopPlatform::resolve_process_cwd should return None for any PID, got: {:?}",
        result
    );
}

#[test]
fn noop_platform_resolve_process_cwd_returns_none_via_dyn_platform() {
    // Also verify the method is callable through a dyn Platform reference,
    // which confirms it is part of the trait's object-safe interface.
    let platform: &dyn Platform = &NoopPlatform;
    let result = platform.resolve_process_cwd(1);
    assert!(
        result.is_none(),
        "NoopPlatform::resolve_process_cwd via dyn Platform should return None, got: {:?}",
        result
    );
}
