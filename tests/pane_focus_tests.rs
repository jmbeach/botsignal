use botsignal::tmux::CommandRunner;
use botsignal::tmux::is_pane_focused;
use std::sync::Mutex;

// ---------------------------------------------------------------------------
// OutputCapturingCommandRunner: a mock that returns configurable stdout.
// ---------------------------------------------------------------------------

struct OutputCapturingCommandRunner {
    stdout: String,
    should_fail: bool,
    commands: Mutex<Vec<(String, Vec<String>)>>,
}

impl OutputCapturingCommandRunner {
    fn with_stdout(stdout: impl Into<String>) -> Self {
        Self {
            stdout: stdout.into(),
            should_fail: false,
            commands: Mutex::new(Vec::new()),
        }
    }

    fn failing() -> Self {
        Self {
            stdout: String::new(),
            should_fail: true,
            commands: Mutex::new(Vec::new()),
        }
    }
}

impl CommandRunner for OutputCapturingCommandRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<(), std::io::Error> {
        self.commands.lock().unwrap().push((
            program.to_string(),
            args.iter().map(|s| s.to_string()).collect(),
        ));
        if self.should_fail {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Other,
                "simulated failure",
            ));
        }
        Ok(())
    }

    fn run_with_output(
        &self,
        program: &str,
        args: &[&str],
    ) -> Result<std::process::Output, std::io::Error> {
        self.commands.lock().unwrap().push((
            program.to_string(),
            args.iter().map(|s| s.to_string()).collect(),
        ));
        if self.should_fail {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Other,
                "simulated failure",
            ));
        }
        Ok(std::process::Output {
            status: std::process::ExitStatus::default(),
            stdout: self.stdout.as_bytes().to_vec(),
            stderr: Vec::new(),
        })
    }
}

// ---------------------------------------------------------------------------
// is_pane_focused returns true when all three flags are 1
// ---------------------------------------------------------------------------

// @spec PLAT-TMUX-004
#[test]
fn is_pane_focused_returns_true_when_all_flags_are_1() {
    let runner = OutputCapturingCommandRunner::with_stdout("1 1 1\n");
    let result = is_pane_focused("%42", &runner);
    assert!(
        result,
        "is_pane_focused should return true when session_attached=1, window_active=1, pane_active=1"
    );
}

// ---------------------------------------------------------------------------
// is_pane_focused returns false when window is not active
// ---------------------------------------------------------------------------

// @spec PLAT-TMUX-004
#[test]
fn is_pane_focused_returns_false_when_window_is_not_active() {
    let runner = OutputCapturingCommandRunner::with_stdout("1 0 1\n");
    let result = is_pane_focused("%42", &runner);
    assert!(
        !result,
        "is_pane_focused should return false when window_active=0"
    );
}

// ---------------------------------------------------------------------------
// is_pane_focused returns false when session is detached
// ---------------------------------------------------------------------------

// @spec PLAT-TMUX-004
#[test]
fn is_pane_focused_returns_false_when_session_is_detached() {
    let runner = OutputCapturingCommandRunner::with_stdout("0 1 1\n");
    let result = is_pane_focused("%42", &runner);
    assert!(
        !result,
        "is_pane_focused should return false when session_attached=0"
    );
}

// ---------------------------------------------------------------------------
// is_pane_focused returns false when tmux command fails
// ---------------------------------------------------------------------------

// @spec PLAT-TMUX-005
#[test]
fn is_pane_focused_returns_false_when_tmux_command_fails() {
    let runner = OutputCapturingCommandRunner::failing();
    let result = is_pane_focused("%42", &runner);
    assert!(
        !result,
        "is_pane_focused should return false when the tmux command returns an error"
    );
}
