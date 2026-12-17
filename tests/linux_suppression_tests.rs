// Tests for LinuxPlatform::should_suppress_notification.
//
// The Linux implementation checks whether the user is already looking at the
// relevant pane using xdotool instead of macOS Accessibility APIs:
//
//   - "Is terminal frontmost?" → xdotool getactivewindow getwindowclassname
//     (compare returned class to WM_CLASS for the terminal app)
//   - "How many windows?" → xdotool search --class <wm_class> (count lines)
//   - Tmux focus → is_pane_focused via tmux display-message (cross-platform)
//
// Suppression rules:
//   1. tmux pane focused AND terminal frontmost (class matches)  → suppress
//   2. tmux pane focused AND terminal NOT frontmost              → don't suppress
//   3. tmux pane NOT focused (any frontmost state)               → don't suppress
//   4. non-tmux + terminal frontmost + exactly 1 window          → suppress
//   5. non-tmux + terminal frontmost + multiple windows          → don't suppress
//

#[cfg(target_os = "linux")]
mod linux_suppression_tests {
    use botsignal::platform::linux::LinuxPlatform;
    use botsignal::platform::Platform;
    use botsignal::tmux::CommandRunner;
    use std::sync::Mutex;

    // -----------------------------------------------------------------------
    // ScriptedCommandRunner
    //
    // Returns pre-scripted stdout for each successive run_with_output call, in
    // the order they are consumed. Simulates xdotool and tmux responses.
    // -----------------------------------------------------------------------

    struct ScriptedCommandRunner {
        /// Remaining scripted outputs, consumed front-to-back.
        outputs: Mutex<Vec<Result<String, String>>>,
        /// All commands that have been executed.
        commands: Mutex<Vec<(String, Vec<String>)>>,
    }

    impl ScriptedCommandRunner {
        fn new(outputs: Vec<Result<String, String>>) -> Self {
            Self {
                outputs: Mutex::new(outputs),
                commands: Mutex::new(Vec::new()),
            }
        }

    }

    impl CommandRunner for ScriptedCommandRunner {
        fn run(&self, program: &str, args: &[&str]) -> Result<(), std::io::Error> {
            self.commands.lock().unwrap().push((
                program.to_string(),
                args.iter().map(|s| s.to_string()).collect(),
            ));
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
            let mut outputs = self.outputs.lock().unwrap();
            let next = outputs
                .drain(..1)
                .next()
                .unwrap_or_else(|| Ok(String::new()));
            match next {
                Ok(stdout) => Ok(std::process::Output {
                    status: std::process::ExitStatus::default(),
                    stdout: stdout.into_bytes(),
                    stderr: Vec::new(),
                }),
                Err(msg) => Err(std::io::Error::new(std::io::ErrorKind::Other, msg)),
            }
        }
    }

    // -----------------------------------------------------------------------
    // cla-ca9z Case 1: tmux pane focused + terminal frontmost → suppress
    //
    // Mock responses (in order):
    //   1. tmux display-message ... → "1 1 1\n"   (pane is fully focused)
    //   2. xdotool getactivewindow → "7777\n"     (some window ID)
    //   3. xdotool getwindowclassname 7777 → "ghostty\n"  (matches Ghostty's WM_CLASS)
    // -----------------------------------------------------------------------

    // @spec PLAT-LINUX-018
    #[test]
    fn should_suppress_returns_true_when_pane_focused_and_terminal_is_frontmost() {
        let runner = ScriptedCommandRunner::new(vec![
            Ok("1 1 1\n".to_string()),  // tmux display-message: pane fully focused
            Ok("7777\n".to_string()),   // xdotool getactivewindow
            Ok("ghostty\n".to_string()), // xdotool getwindowclassname: matches Ghostty
        ]);

        let platform = LinuxPlatform::with_command_runner(Box::new(runner));
        let result = platform.should_suppress_notification(Some("%42"), "Ghostty");

        assert!(
            result,
            "should suppress when tmux pane is focused and the terminal (Ghostty) is the frontmost window"
        );
    }

    // -----------------------------------------------------------------------
    // cla-ca9z Case 2: tmux pane focused + terminal NOT frontmost → don't suppress
    //
    // Mock responses:
    //   1. tmux display-message → "1 1 1\n"      (pane fully focused)
    //   2. xdotool getactivewindow → "8888\n"
    //   3. xdotool getwindowclassname 8888 → "Navigator\n"  (Firefox, not Ghostty)
    // -----------------------------------------------------------------------

    // @spec PLAT-LINUX-018
    #[test]
    fn should_suppress_returns_false_when_pane_focused_but_terminal_is_not_frontmost() {
        let runner = ScriptedCommandRunner::new(vec![
            Ok("1 1 1\n".to_string()),    // tmux display-message: pane fully focused
            Ok("8888\n".to_string()),     // xdotool getactivewindow
            Ok("Navigator\n".to_string()), // xdotool getwindowclassname: Firefox, not Ghostty
        ]);

        let platform = LinuxPlatform::with_command_runner(Box::new(runner));
        let result = platform.should_suppress_notification(Some("%42"), "Ghostty");

        assert!(
            !result,
            "should NOT suppress when tmux pane is focused but the frontmost window is not the terminal"
        );
    }

    // -----------------------------------------------------------------------
    // cla-ca9z Case 3: tmux pane NOT focused → don't suppress
    //
    // Mock responses:
    //   1. tmux display-message → "1 0 1\n"      (window not active → pane not focused)
    // (No xdotool calls needed: early return once pane focus check fails.)
    // -----------------------------------------------------------------------

    // @spec PLAT-LINUX-018
    #[test]
    fn should_suppress_returns_false_when_tmux_pane_is_not_focused() {
        let runner = ScriptedCommandRunner::new(vec![
            Ok("1 0 1\n".to_string()), // tmux display-message: window not active
        ]);

        let platform = LinuxPlatform::with_command_runner(Box::new(runner));
        let result = platform.should_suppress_notification(Some("%42"), "Ghostty");

        assert!(
            !result,
            "should NOT suppress when the tmux pane is not focused (window_active=0)"
        );
    }

    // -----------------------------------------------------------------------
    // cla-ca9z Case 4: non-tmux + terminal frontmost + exactly 1 window → suppress
    //
    // Mock responses:
    //   1. xdotool getactivewindow → "1111\n"
    //   2. xdotool getwindowclassname 1111 → "ghostty\n"   (terminal IS frontmost)
    //   3. xdotool search --class ghostty → "1111\n"       (only 1 window)
    // -----------------------------------------------------------------------

    // @spec PLAT-LINUX-019
    #[test]
    fn should_suppress_returns_true_when_no_tmux_pane_and_terminal_frontmost_with_single_window() {
        let runner = ScriptedCommandRunner::new(vec![
            Ok("1111\n".to_string()),   // xdotool getactivewindow
            Ok("ghostty\n".to_string()), // xdotool getwindowclassname: is frontmost
            Ok("1111\n".to_string()),   // xdotool search --class ghostty → 1 result
        ]);

        let platform = LinuxPlatform::with_command_runner(Box::new(runner));
        let result = platform.should_suppress_notification(None, "Ghostty");

        assert!(
            result,
            "should suppress when not in tmux, the terminal is frontmost, and it has exactly one window"
        );
    }

    // -----------------------------------------------------------------------
    // cla-ca9z Case 5: non-tmux + terminal frontmost + multiple windows → don't suppress
    //
    // When there are multiple windows open, we cannot tell which one the user
    // is looking at, so we send the notification.
    //
    // Mock responses:
    //   1. xdotool getactivewindow → "2222\n"
    //   2. xdotool getwindowclassname 2222 → "ghostty\n"   (terminal IS frontmost)
    //   3. xdotool search --class ghostty → "2222\n3333\n4444\n"  (3 windows)
    // -----------------------------------------------------------------------

    // @spec PLAT-LINUX-019
    #[test]
    fn should_suppress_returns_false_when_no_tmux_pane_and_terminal_frontmost_with_multiple_windows(
    ) {
        let runner = ScriptedCommandRunner::new(vec![
            Ok("2222\n".to_string()),             // xdotool getactivewindow
            Ok("ghostty\n".to_string()),           // xdotool getwindowclassname: is frontmost
            Ok("2222\n3333\n4444\n".to_string()), // xdotool search --class ghostty → 3 windows
        ]);

        let platform = LinuxPlatform::with_command_runner(Box::new(runner));
        let result = platform.should_suppress_notification(None, "Ghostty");

        assert!(
            !result,
            "should NOT suppress when not in tmux, the terminal is frontmost, but it has multiple windows (ambiguous which the user sees)"
        );
    }
}
