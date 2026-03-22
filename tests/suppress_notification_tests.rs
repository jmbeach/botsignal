use claudewatch::tmux::{CommandRunner, MockNativeAppActivator, NoopNativeAppActivator, NativeAppActivator};
use claudewatch::tmux::should_suppress_notification;
use std::sync::Mutex;

// ---------------------------------------------------------------------------
// FocusedMockCommandRunner: returns "1 1 1" from tmux display-message,
// simulating a pane that is fully focused (session attached, window active,
// pane active).
// ---------------------------------------------------------------------------

struct FocusedMockCommandRunner {
    commands: Mutex<Vec<(String, Vec<String>)>>,
}

impl FocusedMockCommandRunner {
    fn new() -> Self {
        Self {
            commands: Mutex::new(Vec::new()),
        }
    }
}

impl CommandRunner for FocusedMockCommandRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<(), std::io::Error> {
        self.commands.lock().unwrap().push((
            program.to_string(),
            args.iter().map(|s| s.to_string()).collect(),
        ));
        Ok(())
    }

    // run_with_output returns "1 1 1" to simulate a fully focused pane.
    fn run_with_output(
        &self,
        program: &str,
        args: &[&str],
    ) -> Result<std::process::Output, std::io::Error> {
        self.commands.lock().unwrap().push((
            program.to_string(),
            args.iter().map(|s| s.to_string()).collect(),
        ));
        Ok(std::process::Output {
            status: std::process::ExitStatus::default(),
            stdout: b"1 1 1\n".to_vec(),
            stderr: Vec::new(),
        })
    }
}

// ---------------------------------------------------------------------------
// UnfocusedMockCommandRunner: returns "1 0 1" from tmux display-message,
// simulating a pane whose window is not the active window (not fully focused).
// ---------------------------------------------------------------------------

struct UnfocusedMockCommandRunner {
    commands: Mutex<Vec<(String, Vec<String>)>>,
}

impl UnfocusedMockCommandRunner {
    fn new() -> Self {
        Self {
            commands: Mutex::new(Vec::new()),
        }
    }
}

impl CommandRunner for UnfocusedMockCommandRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<(), std::io::Error> {
        self.commands.lock().unwrap().push((
            program.to_string(),
            args.iter().map(|s| s.to_string()).collect(),
        ));
        Ok(())
    }

    // run_with_output returns "1 0 1" to simulate a pane in a non-active window.
    fn run_with_output(
        &self,
        program: &str,
        args: &[&str],
    ) -> Result<std::process::Output, std::io::Error> {
        self.commands.lock().unwrap().push((
            program.to_string(),
            args.iter().map(|s| s.to_string()).collect(),
        ));
        Ok(std::process::Output {
            status: std::process::ExitStatus::default(),
            stdout: b"1 0 1\n".to_vec(),
            stderr: Vec::new(),
        })
    }
}

// ---------------------------------------------------------------------------
// cla-k2n7: NoopNativeAppActivator window_count returns 0
// ---------------------------------------------------------------------------

#[test]
fn noop_native_app_activator_window_count_returns_0() {
    // `window_count` does not exist on the NativeAppActivator trait yet — this
    // will fail to compile, confirming the red phase of TDD.
    let activator = NoopNativeAppActivator;
    let count = activator.window_count(12345);
    assert_eq!(
        count, 0,
        "NoopNativeAppActivator::window_count should return 0"
    );
}

// ---------------------------------------------------------------------------
// cla-o23h: should_suppress - tmux pane focused + terminal frontmost → suppress
// ---------------------------------------------------------------------------

#[test]
fn should_suppress_returns_true_when_pane_focused_and_terminal_frontmost() {
    // Pane "%42" is fully focused (runner returns "1 1 1").
    // Terminal app PID is 42. Frontmost PID is Some(42) — same app, so terminal
    // is the frontmost application.
    // Expected: should_suppress_notification returns true → suppress the notification.
    let runner = FocusedMockCommandRunner::new();
    let activator = MockNativeAppActivator { pid: 42 };
    let frontmost_pid = Some(42i32);

    let result = should_suppress_notification(
        Some("%42"),
        "Ghostty",
        &runner,
        &activator,
        frontmost_pid,
    );

    assert!(
        result,
        "should_suppress_notification should return true when the tmux pane is fully focused and the terminal is the frontmost application"
    );
}

// ---------------------------------------------------------------------------
// cla-ik1n: should_suppress - tmux pane focused + terminal NOT frontmost → send
// ---------------------------------------------------------------------------

#[test]
fn should_suppress_returns_false_when_pane_focused_but_terminal_not_frontmost() {
    // Pane "%42" is fully focused (runner returns "1 1 1").
    // Terminal app PID is 42 (MockNativeAppActivator). Frontmost PID is Some(999) —
    // a different PID, so the terminal is NOT the frontmost application.
    // Expected: should_suppress_notification returns false → send the notification.
    let runner = FocusedMockCommandRunner::new();
    let activator = MockNativeAppActivator { pid: 42 };
    let frontmost_pid = Some(999i32);

    let result = should_suppress_notification(
        Some("%42"),
        "Ghostty",
        &runner,
        &activator,
        frontmost_pid,
    );

    assert!(
        !result,
        "should_suppress_notification should return false when the tmux pane is focused but the terminal is NOT the frontmost application"
    );
}

// ---------------------------------------------------------------------------
// cla-a0kv: should_suppress - tmux pane NOT focused → send
// ---------------------------------------------------------------------------

#[test]
fn should_suppress_returns_false_when_pane_not_focused() {
    // Pane "%42" is NOT fully focused (runner returns "1 0 1" — window not active).
    // Terminal app PID is 42. Frontmost PID is Some(42) — terminal is frontmost.
    // Despite the terminal being frontmost, the pane is not focused, so we send.
    // Expected: should_suppress_notification returns false → send the notification.
    let runner = UnfocusedMockCommandRunner::new();
    let activator = MockNativeAppActivator { pid: 42 };
    let frontmost_pid = Some(42i32);

    let result = should_suppress_notification(
        Some("%42"),
        "Ghostty",
        &runner,
        &activator,
        frontmost_pid,
    );

    assert!(
        !result,
        "should_suppress_notification should return false when the tmux pane is NOT fully focused (even if the terminal is frontmost)"
    );
}

// ---------------------------------------------------------------------------
// cla-u21k: should_suppress - no tmux pane + frontmost + 1 window → suppress
// ---------------------------------------------------------------------------

#[test]
fn should_suppress_returns_true_when_no_tmux_pane_and_terminal_frontmost_with_single_window() {
    // No tmux pane (non-tmux session). Terminal app PID is 42 (MockNativeAppActivator).
    // Frontmost PID is Some(42) — terminal is frontmost.
    // MockNativeAppActivator::window_count returns 1 — exactly one window.
    // Expected: should_suppress_notification returns true → suppress the notification.
    let runner = FocusedMockCommandRunner::new();
    let activator = MockNativeAppActivator { pid: 42 };
    let frontmost_pid = Some(42i32);

    let result = should_suppress_notification(
        None,
        "Ghostty",
        &runner,
        &activator,
        frontmost_pid,
    );

    assert!(
        result,
        "should_suppress_notification should return true when there is no tmux pane, the terminal is frontmost, and it has exactly one window"
    );
}

// ---------------------------------------------------------------------------
// cla-7sys: should_suppress - no tmux pane + frontmost + multiple windows → send
// ---------------------------------------------------------------------------

/// A mock activator that reports a configurable window count, used to simulate
/// a terminal application with multiple open windows.
struct MultiWindowMockActivator {
    pid: i32,
    window_count: usize,
}

impl NativeAppActivator for MultiWindowMockActivator {
    fn find_app(&self, _app_name: &str) -> Option<i32> {
        Some(self.pid)
    }

    fn raise_window(&self, _pid: i32) {}

    fn click_titlebar(&self, _pid: i32) {}

    fn window_count(&self, _pid: i32) -> usize {
        self.window_count
    }

    fn frontmost_pid(&self) -> Option<i32> {
        Some(self.pid)
    }
}

#[test]
fn should_suppress_returns_false_when_no_tmux_pane_and_terminal_frontmost_with_multiple_windows() {
    // No tmux pane (non-tmux session). Terminal app PID is 42. Frontmost PID is
    // Some(42) — terminal is frontmost. The activator reports 3 windows — more
    // than one, so we cannot determine which window the user is looking at.
    // Expected: should_suppress_notification returns false → send the notification.
    let runner = FocusedMockCommandRunner::new();
    let activator = MultiWindowMockActivator {
        pid: 42,
        window_count: 3,
    };
    let frontmost_pid = Some(42i32);

    let result = should_suppress_notification(
        None,
        "Ghostty",
        &runner,
        &activator,
        frontmost_pid,
    );

    assert!(
        !result,
        "should_suppress_notification should return false when there is no tmux pane, the terminal is frontmost, but it has multiple windows (ambiguous which window the user sees)"
    );
}
