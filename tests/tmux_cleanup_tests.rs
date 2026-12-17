// Tests for cla-tclu: tmux.rs has no OS-specific code after refactor
//
// These tests verify that the cross-platform items that SHOULD remain in
// botsignal::tmux are accessible and functional, and document (via
// commented-out imports) the macOS-specific items that must NOT be present
// after the refactor.
//
// The tests in this file will COMPILE AND PASS for items that already exist.
// The real signal is the commented-out block at the bottom: uncommenting those
// imports should produce a compile error once the refactor is complete
// (because the items will have been deleted from tmux.rs).
//
// Currently (before the refactor), the commented-out imports WOULD compile,
// which means the "should not exist" check is enforced only after
// implementation. The test file is written in anticipation of the refactor.

use botsignal::tmux::{
    CommandRunner,
    NoopCommandRunner,
    RealCommandRunner,
    TmuxContext,
    focus_tmux_pane,
    is_pane_focused,
    resolve_tmux_context,
    validate_pane_id,
};

// ---------------------------------------------------------------------------
// validate_pane_id: cross-platform item must remain accessible.
// ---------------------------------------------------------------------------

// @spec PLAT-TMUX-001
#[test]
fn validate_pane_id_accepts_valid_pane_id() {
    assert!(
        validate_pane_id("%0").is_ok(),
        "validate_pane_id should accept '%0'"
    );
    assert!(
        validate_pane_id("%42").is_ok(),
        "validate_pane_id should accept '%42'"
    );
    assert!(
        validate_pane_id("%99999").is_ok(),
        "validate_pane_id should accept '%99999'"
    );
}

// @spec PLAT-TMUX-001
#[test]
fn validate_pane_id_rejects_invalid_pane_ids() {
    assert!(
        validate_pane_id("42").is_err(),
        "validate_pane_id should reject '42' (no leading %)"
    );
    assert!(
        validate_pane_id("%").is_err(),
        "validate_pane_id should reject '%' (no digits)"
    );
    assert!(
        validate_pane_id("%abc").is_err(),
        "validate_pane_id should reject '%abc' (non-digit suffix)"
    );
}

// ---------------------------------------------------------------------------
// CommandRunner trait: cross-platform item must remain accessible.
// ---------------------------------------------------------------------------

struct EchoCommandRunner {
    recorded: std::sync::Mutex<Vec<String>>,
}

impl EchoCommandRunner {
    fn new() -> Self {
        Self {
            recorded: std::sync::Mutex::new(Vec::new()),
        }
    }
}

impl CommandRunner for EchoCommandRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<(), std::io::Error> {
        let call = format!("{} {}", program, args.join(" "));
        self.recorded.lock().unwrap().push(call);
        Ok(())
    }

    fn run_with_output(
        &self,
        program: &str,
        args: &[&str],
    ) -> Result<std::process::Output, std::io::Error> {
        let call = format!("{} {}", program, args.join(" "));
        self.recorded.lock().unwrap().push(call);
        Ok(std::process::Output {
            status: std::process::ExitStatus::default(),
            stdout: Vec::new(),
            stderr: Vec::new(),
        })
    }
}

// @spec PLAT-TMUX-006
#[test]
fn command_runner_trait_is_implementable_by_custom_type() {
    let runner = EchoCommandRunner::new();
    let result = runner.run("echo", &["hello"]);
    assert!(result.is_ok(), "Custom CommandRunner::run should return Ok(())");
    let recorded = runner.recorded.lock().unwrap();
    assert_eq!(recorded[0], "echo hello");
}

// ---------------------------------------------------------------------------
// NoopCommandRunner: cross-platform item must remain accessible.
// ---------------------------------------------------------------------------

// @spec PLAT-TMUX-006
#[test]
fn noop_command_runner_run_returns_ok() {
    let runner = NoopCommandRunner;
    let result = runner.run("any-command", &["arg1", "arg2"]);
    assert!(
        result.is_ok(),
        "NoopCommandRunner::run should return Ok(())"
    );
}

// @spec PLAT-TMUX-006
#[test]
fn noop_command_runner_run_with_output_returns_ok() {
    let runner = NoopCommandRunner;
    let result = runner.run_with_output("any-command", &["arg1"]);
    assert!(
        result.is_ok(),
        "NoopCommandRunner::run_with_output should return Ok(...)"
    );
}

// ---------------------------------------------------------------------------
// RealCommandRunner: cross-platform item must remain accessible.
// (We just verify it can be constructed and used as a dyn CommandRunner.)
// ---------------------------------------------------------------------------

// @spec PLAT-TMUX-006
#[test]
fn real_command_runner_is_usable_as_dyn_command_runner() {
    let runner: Box<dyn CommandRunner> = Box::new(RealCommandRunner);
    // Simply holding it as a trait object confirms the type is accessible and
    // satisfies the trait bounds.
    drop(runner);
}

// ---------------------------------------------------------------------------
// TmuxContext: cross-platform item must remain accessible.
// ---------------------------------------------------------------------------

#[test]
fn tmux_context_struct_fields_are_accessible() {
    let ctx = TmuxContext {
        session_name: "my-session".to_string(),
        window_name: "my-window".to_string(),
    };
    assert_eq!(ctx.session_name, "my-session");
    assert_eq!(ctx.window_name, "my-window");
}

// ---------------------------------------------------------------------------
// resolve_tmux_context: cross-platform item must remain accessible.
// (Returns None in environments without tmux — that is acceptable.)
// ---------------------------------------------------------------------------

// @spec PLAT-TMUX-007
#[test]
fn resolve_tmux_context_does_not_panic_for_valid_pane_id() {
    // Returns None when tmux is unavailable; must not panic.
    let _ = resolve_tmux_context("%42");
}

// @spec PLAT-TMUX-007
#[test]
fn resolve_tmux_context_returns_none_for_invalid_pane_id() {
    let result = resolve_tmux_context("not-a-pane-id");
    assert!(
        result.is_none(),
        "resolve_tmux_context should return None for invalid pane IDs"
    );
}

// ---------------------------------------------------------------------------
// focus_tmux_pane: cross-platform item must remain accessible.
// ---------------------------------------------------------------------------

// @spec PLAT-TMUX-003
#[test]
fn focus_tmux_pane_with_noop_runner_returns_ok() {
    let runner = NoopCommandRunner;
    let result = focus_tmux_pane("%42", &runner);
    assert!(
        result.is_ok(),
        "focus_tmux_pane with NoopCommandRunner should return Ok(())"
    );
}

// ---------------------------------------------------------------------------
// is_pane_focused: cross-platform item must remain accessible.
// ---------------------------------------------------------------------------

// @spec PLAT-TMUX-005
#[test]
fn is_pane_focused_with_noop_runner_does_not_panic() {
    let runner = NoopCommandRunner;
    // NoopCommandRunner returns empty output, so is_pane_focused will return false.
    let result = is_pane_focused("%42", &runner);
    // We just confirm it doesn't panic; the return value depends on output parsing.
    let _ = result;
}

// ---------------------------------------------------------------------------
// ITEMS THAT MUST NOT EXIST IN tmux.rs AFTER THE REFACTOR
//
// The following imports are intentionally commented out. Once the refactor is
// complete (cla-tclu implementation), uncommenting any of these lines should
// produce a compile error because these items will have been removed from
// botsignal::tmux and relocated to platform/macos.rs.
//
// To manually verify the refactor removed these items, uncomment one line at
// a time and confirm `cargo build` fails.
// ---------------------------------------------------------------------------

// MUST NOT compile after refactor — NativeAppActivator removed from tmux.rs:
// use botsignal::tmux::NativeAppActivator;

// MUST NOT compile after refactor — RealNativeAppActivator removed from tmux.rs:
// use botsignal::tmux::RealNativeAppActivator;

// MUST NOT compile after refactor — NoopNativeAppActivator removed from tmux.rs:
// use botsignal::tmux::NoopNativeAppActivator;

// MUST NOT compile after refactor — MockNativeAppActivator removed from tmux.rs:
// use botsignal::tmux::MockNativeAppActivator;

// MUST NOT compile after refactor — activate_terminal removed from tmux.rs:
// use botsignal::tmux::activate_terminal;

// MUST NOT compile after refactor — frontmost_pid removed from tmux.rs:
// use botsignal::tmux::frontmost_pid;

// MUST NOT compile after refactor — should_suppress_notification removed from tmux.rs:
// use botsignal::tmux::should_suppress_notification;

// ---------------------------------------------------------------------------
// Positive assertion: after the refactor, the items above should only be
// accessible through the platform module (for macOS), not through tmux.
// This test documents that intent but cannot enforce it at compile time from
// this file while the items still exist in tmux.rs.
// ---------------------------------------------------------------------------

#[test]
fn tmux_module_documents_which_items_must_be_removed() {
    // This test always passes — it exists as documentation alongside the
    // commented-out imports above. The real enforcement is:
    //   1. The commented-out imports above should fail to compile post-refactor.
    //   2. The platform module should expose the macOS-specific behavior instead.
    //
    // Items to be removed from botsignal::tmux:
    //   - NativeAppActivator (trait)
    //   - RealNativeAppActivator
    //   - NoopNativeAppActivator
    //   - MockNativeAppActivator
    //   - activate_terminal
    //   - frontmost_pid
    //   - should_suppress_notification (the free function)
    //
    // Items that must remain in botsignal::tmux (all tested above):
    //   - validate_pane_id
    //   - CommandRunner (trait)
    //   - RealCommandRunner
    //   - NoopCommandRunner
    //   - focus_tmux_pane
    //   - is_pane_focused
    //   - TmuxContext
    //   - resolve_tmux_context
}
