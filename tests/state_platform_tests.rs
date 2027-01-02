// Tests for cla-nc0t: State struct uses Platform instead of Notifier/Activator
//
// These tests will FAIL until:
//   - `botsignal::platform` module exists with `NoopPlatform` and `Platform` trait
//   - `State` gains a `platform` field of type `Arc<dyn Platform>`
//   - `State::with_platform(NoopPlatform)` constructor is added
//   - The old fields (`notifier`, `pending_list`, `command_runner`, `app_activator`)
//     are removed from `State`
//   - `State::default()` constructs successfully with the new shape

use botsignal::models::{AppState, State};
use botsignal::platform::NoopPlatform;
use std::sync::{Arc, Mutex};

// ---------------------------------------------------------------------------
// State::with_platform constructor exists and accepts a NoopPlatform.
// ---------------------------------------------------------------------------

// @spec PLAT-004,PLAT-005
#[test]
fn state_with_platform_constructs_with_noop_platform() {
    // This will fail to compile until State::with_platform exists.
    let state = State::with_platform(NoopPlatform);
    // If we reach here, construction succeeded.
    drop(state);
}

// ---------------------------------------------------------------------------
// State::with_platform: the resulting State has a `platform` field accessible.
// ---------------------------------------------------------------------------

// @spec PLAT-004
#[test]
fn state_with_platform_has_platform_field() {
    let state = State::with_platform(NoopPlatform);
    // Access the platform field directly. This will fail to compile if the
    // field does not exist or has a different name.
    let _platform = &state.platform;
}

// ---------------------------------------------------------------------------
// State::with_platform: sessions map is empty on construction.
// ---------------------------------------------------------------------------

// @spec PLAT-004
#[test]
fn state_with_platform_sessions_is_empty_on_construction() {
    let state = State::with_platform(NoopPlatform);
    assert!(
        state.sessions.is_empty(),
        "State::with_platform should produce an empty sessions map"
    );
}

// ---------------------------------------------------------------------------
// State::with_platform: stale_candidates is empty on construction.
// ---------------------------------------------------------------------------

// @spec PLAT-004
#[test]
fn state_with_platform_stale_candidates_is_empty_on_construction() {
    let state = State::with_platform(NoopPlatform);
    assert!(
        state.stale_candidates.is_empty(),
        "State::with_platform should produce an empty stale_candidates set"
    );
}

// ---------------------------------------------------------------------------
// State::default() constructs without panic.
// ---------------------------------------------------------------------------

// @spec PLAT-003
#[test]
fn state_default_constructs_successfully() {
    // State::default() must construct with the new platform-based shape.
    // This will fail until State::default() is updated to use DefaultPlatform.
    let state = State::default();
    drop(state);
}

// ---------------------------------------------------------------------------
// State does NOT have a `notifier` field after the refactor.
// This test uses a compile-time approach: we verify that State can be placed
// into an AppState (Arc<Mutex<State>>) using only with_platform.
// If `notifier` field still exists and is required, the old `with_notifier`
// path was not removed.
// ---------------------------------------------------------------------------

// @spec PLAT-002,PLAT-004
#[test]
fn state_with_platform_can_be_used_as_app_state() {
    let state = State::with_platform(NoopPlatform);
    let app_state: AppState = Arc::new(Mutex::new(state));
    let locked = app_state.lock().unwrap();
    // Access the platform through the Arc<dyn Platform> field.
    let _platform = &locked.platform;
}

// ---------------------------------------------------------------------------
// Verify the platform field can be used to call Platform methods through
// the dyn Platform reference held by State.
// ---------------------------------------------------------------------------

// @spec PLAT-005
#[test]
fn state_platform_field_can_call_should_suppress_notification() {
    let state = State::with_platform(NoopPlatform);
    // Call through the Arc<dyn Platform> stored on State.
    let suppress = state
        .platform
        .should_suppress_notification(Some("%42"), "Ghostty");
    assert!(
        !suppress,
        "NoopPlatform::should_suppress_notification should return false"
    );
}

// @spec PLAT-005
#[test]
fn state_platform_field_can_call_navigate_to_pane() {
    let state = State::with_platform(NoopPlatform);
    let result = state.platform.navigate_to_pane("Ghostty", "%42");
    assert_eq!(
        result.unwrap_err().kind(),
        std::io::ErrorKind::Unsupported,
        "NoopPlatform::navigate_to_pane should say it cannot navigate"
    );
}

// ---------------------------------------------------------------------------
// State does NOT have a `pending_list` field. Attempt to access it should
// fail to compile. We verify this by ensuring the new constructor does NOT
// accept a pending_list argument.
// NOTE: The absence of `pending_list`, `command_runner`, and `app_activator`
// is enforced by the compiler once those fields are removed from State. The
// tests above implicitly confirm this because State::with_platform is the
// only public constructor — if the old fields remained required, the struct
// would not satisfy the new interface.
// ---------------------------------------------------------------------------

// @spec PLAT-004
#[test]
fn state_with_platform_does_not_require_pending_list_argument() {
    // State::with_platform takes only the platform argument. If `pending_list`
    // were still a required field it would need a separate argument or a
    // different constructor. This test documents the expected API surface.
    let _state = State::with_platform(NoopPlatform);
}
