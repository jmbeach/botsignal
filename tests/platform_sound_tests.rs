// Tests that Platform::send_notification accepts the `sound` parameter.

use botsignal::platform::{NoopPlatform, Platform};
use std::sync::{Arc, Mutex};

// ---------------------------------------------------------------------------
// Minimal platform implementation that uses the NEW send_notification signature
// with the sound parameter.  This will fail to compile until the trait is updated.
// ---------------------------------------------------------------------------

struct SimplePlatform;

impl Platform for SimplePlatform {
    fn check_prerequisites(&self) {}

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
        // no-op test implementation
    }

    fn run_poll_loop(&self) {}

    fn dismiss_notification(&self, _session_id: &str) {}

    fn has_pending_notification(&self, _session_id: &str, _state: &str) -> bool {
        false
    }

    fn navigate_to_pane(&self, _app_name: &str, _pane_id: &str) -> Result<(), std::io::Error> {
        Ok(())
    }

    fn should_suppress_notification(&self, _tmux_pane: Option<&str>, _terminal_app: &str) -> bool {
        false
    }
}

// ---------------------------------------------------------------------------
// Test: a custom Platform impl compiles with the new sound parameter signature
// ---------------------------------------------------------------------------

#[test]
fn platform_impl_with_sound_parameter_compiles() {
    let platform = SimplePlatform;
    // Call with Some sound — must not panic
    platform.send_notification(
        "Test title",
        None,
        "Test message",
        "session-abc",
        None,
        "Ghostty",
        Some("Ping"),
        "idle",
    );
}

#[test]
fn platform_impl_with_no_sound_parameter_compiles() {
    let platform = SimplePlatform;
    // Call with None sound — must not panic
    platform.send_notification(
        "Test title",
        None,
        "Test message",
        "session-abc",
        None,
        "Ghostty",
        None,
        "idle",
    );
}

// ---------------------------------------------------------------------------
// Test: NoopPlatform compiles with the new sound parameter signature
// ---------------------------------------------------------------------------

// @spec PLAT-005
#[test]
fn noop_platform_send_notification_accepts_sound_some() {
    let platform = NoopPlatform;
    // Must not panic. sound = Some("Ping")
    platform.send_notification(
        "Claude finished",
        Some("Session abc123"),
        "Claude finished the task",
        "abc123",
        Some("%42"),
        "Ghostty",
        Some("Ping"),
        "idle",
    );
}

// @spec PLAT-005
#[test]
fn noop_platform_send_notification_accepts_sound_none() {
    let platform = NoopPlatform;
    // Must not panic. sound = None
    platform.send_notification(
        "Claude finished",
        None,
        "Claude finished the task",
        "abc123",
        None,
        "Terminal",
        None,
        "idle",
    );
}

// @spec PLAT-005
#[test]
fn noop_platform_send_notification_accepts_sound_none_value() {
    let platform = NoopPlatform;
    // sound = Some("none") means silent notification
    platform.send_notification(
        "Claude finished",
        None,
        "Claude finished the task",
        "abc123",
        None,
        "Terminal",
        Some("none"),
        "idle",
    );
}

// ---------------------------------------------------------------------------
// Test: Platform trait is object-safe with the new sound parameter
// ---------------------------------------------------------------------------

// @spec PLAT-002
#[test]
fn platform_trait_with_sound_is_object_safe() {
    let platform: Arc<dyn Platform> = Arc::new(NoopPlatform);
    // Verify we can call send_notification via dyn Platform with the new signature
    platform.send_notification(
        "Test",
        None,
        "Test message",
        "session-1",
        None,
        "Terminal",
        Some("Glass"),
        "idle",
    );
}

// ---------------------------------------------------------------------------
// Recording platform — verifies the sound value is passed through correctly
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct RecordedSoundCall {
    sound: Option<String>,
}

struct SoundRecordingPlatform {
    calls: Arc<Mutex<Vec<RecordedSoundCall>>>,
}

impl SoundRecordingPlatform {
    fn new() -> (Self, Arc<Mutex<Vec<RecordedSoundCall>>>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        (
            SoundRecordingPlatform {
                calls: calls.clone(),
            },
            calls,
        )
    }
}

impl Platform for SoundRecordingPlatform {
    fn check_prerequisites(&self) {}

    fn send_notification(
        &self,
        _title: &str,
        _subtitle: Option<&str>,
        _message: &str,
        _session_id: &str,
        _pane_id: Option<&str>,
        _terminal_app: &str,
        sound: Option<&str>,
        _state: &str,
    ) {
        let mut calls = self.calls.lock().unwrap();
        calls.push(RecordedSoundCall {
            sound: sound.map(|s| s.to_string()),
        });
    }

    fn run_poll_loop(&self) {}

    fn dismiss_notification(&self, _session_id: &str) {}

    fn has_pending_notification(&self, _session_id: &str, _state: &str) -> bool {
        false
    }

    fn navigate_to_pane(&self, _app_name: &str, _pane_id: &str) -> Result<(), std::io::Error> {
        Ok(())
    }

    fn should_suppress_notification(&self, _tmux_pane: Option<&str>, _terminal_app: &str) -> bool {
        false
    }
}

#[test]
fn platform_receives_sound_some_ping() {
    let (platform, calls) = SoundRecordingPlatform::new();

    platform.send_notification(
        "Alert",
        None,
        "message",
        "sess-1",
        None,
        "Terminal",
        Some("Ping"),
        "idle",
    );

    let recorded = calls.lock().unwrap();
    assert_eq!(recorded.len(), 1);
    assert_eq!(
        recorded[0].sound.as_deref(),
        Some("Ping"),
        "sound should be passed through to the platform implementation"
    );
}

#[test]
fn platform_receives_sound_none_when_not_configured() {
    let (platform, calls) = SoundRecordingPlatform::new();

    platform.send_notification(
        "Alert", None, "message", "sess-1", None, "Terminal", None, "idle",
    );

    let recorded = calls.lock().unwrap();
    assert_eq!(recorded.len(), 1);
    assert_eq!(
        recorded[0].sound, None,
        "sound should be None when not configured"
    );
}
