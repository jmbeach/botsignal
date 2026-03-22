use claudewatch::tmux::{CommandRunner, MockNativeAppActivator, NativeAppActivator};
use claudewatch::tmux::is_pane_focused;
use std::sync::Mutex;

// ---------------------------------------------------------------------------
// OutputCapturingCommandRunner: a mock that implements both `run` and the
// forthcoming `run_with_output` method. Since `run_with_output` does not exist
// on the trait yet, this file will fail to compile — which is the desired TDD
// state until the implementation is added.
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

    // `run_with_output` does not exist on the trait yet — this will cause a
    // compile error, confirming we are in the red / failing-test phase of TDD.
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
// cla-jz8w: is_pane_focused returns true when all three flags are 1
// ---------------------------------------------------------------------------

#[test]
fn is_pane_focused_returns_true_when_all_flags_are_1() {
    // tmux display-message -p -t %42 "#{session_attached} #{window_active} #{pane_active}"
    // returns "1 1 1" → the pane is fully focused
    let runner = OutputCapturingCommandRunner::with_stdout("1 1 1\n");
    let result = is_pane_focused("%42", &runner);
    assert!(
        result,
        "is_pane_focused should return true when session_attached=1, window_active=1, pane_active=1"
    );
}

// ---------------------------------------------------------------------------
// cla-ouu6: is_pane_focused returns false when window is not active
// ---------------------------------------------------------------------------

#[test]
fn is_pane_focused_returns_false_when_window_is_not_active() {
    // window_active = 0 means this window is not the active window in the session
    let runner = OutputCapturingCommandRunner::with_stdout("1 0 1\n");
    let result = is_pane_focused("%42", &runner);
    assert!(
        !result,
        "is_pane_focused should return false when window_active=0"
    );
}

// ---------------------------------------------------------------------------
// cla-lmf0: is_pane_focused returns false when session is detached
// ---------------------------------------------------------------------------

#[test]
fn is_pane_focused_returns_false_when_session_is_detached() {
    // session_attached = 0 means no client is attached to this session
    let runner = OutputCapturingCommandRunner::with_stdout("0 1 1\n");
    let result = is_pane_focused("%42", &runner);
    assert!(
        !result,
        "is_pane_focused should return false when session_attached=0"
    );
}

// ---------------------------------------------------------------------------
// cla-zs4c: is_pane_focused returns false when tmux command fails
// ---------------------------------------------------------------------------

#[test]
fn is_pane_focused_returns_false_when_tmux_command_fails() {
    let runner = OutputCapturingCommandRunner::failing();
    let result = is_pane_focused("%42", &runner);
    assert!(
        !result,
        "is_pane_focused should return false when the tmux command returns an error"
    );
}

// ---------------------------------------------------------------------------
// cla-8mn5: MockNativeAppActivator window_count returns 1
// ---------------------------------------------------------------------------

#[test]
fn mock_native_app_activator_window_count_returns_1() {
    // `window_count` does not exist on the NativeAppActivator trait yet — this
    // will fail to compile, confirming the red phase of TDD.
    let activator = MockNativeAppActivator { pid: 12345 };
    let count = activator.window_count(12345);
    assert_eq!(
        count, 1,
        "MockNativeAppActivator::window_count should return 1"
    );
}
