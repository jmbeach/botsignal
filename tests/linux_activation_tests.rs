// Tests for LinuxPlatform::navigate_to_pane — verifies that the correct
// xdotool commands are issued via the mock CommandRunner, and that tmux pane
// focus commands follow the window activation.
//

#[cfg(target_os = "linux")]
mod linux_activation_tests {
    use botsignal::platform::linux::LinuxPlatform;
    use botsignal::platform::Platform;
    use botsignal::tmux::CommandRunner;
    use std::sync::Mutex;

    // -----------------------------------------------------------------------
    // ScriptedCommandRunner: returns pre-configured stdout for each successive
    // run_with_output call, in order. This lets tests control what xdotool
    // search returns (e.g., a window ID, or an empty string for "not found").
    // -----------------------------------------------------------------------

    struct ScriptedCommandRunner {
        /// Stdout strings returned for each successive run_with_output call.
        outputs: Mutex<Vec<Result<String, String>>>,
        /// All (program, args) pairs recorded so tests can assert on them.
        commands: Mutex<Vec<(String, Vec<String>)>>,
    }

    impl ScriptedCommandRunner {
        /// `outputs` are consumed front-to-back, one per `run_with_output` call.
        /// Use `Ok(s)` for successful output and `Err(msg)` to simulate failure.
        fn new(outputs: Vec<Result<String, String>>) -> Self {
            Self {
                outputs: Mutex::new(outputs),
                commands: Mutex::new(Vec::new()),
            }
        }

        fn recorded_commands(&self) -> Vec<(String, Vec<String>)> {
            self.commands.lock().unwrap().clone()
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
    // cla-tc1r: navigate_to_pane for Ghostty — success path
    //
    // Expected command sequence:
    //   1. xdotool search --class ghostty   → returns "12345\n"
    //   2. xdotool windowactivate 12345
    //   3. tmux commands to focus pane %42 (via focus_tmux_pane)
    // -----------------------------------------------------------------------

    // @spec PLAT-LINUX-011, PLAT-LINUX-016
    #[test]
    fn navigate_to_pane_ghostty_issues_correct_xdotool_commands_on_success() {
        // xdotool search returns a single window ID; windowactivate has no output.
        let runner = ScriptedCommandRunner::new(vec![
            Ok("12345\n".to_string()), // xdotool search --class ghostty
        ]);

        let platform = LinuxPlatform::with_command_runner(Box::new(runner));
        let result = platform.navigate_to_pane("Ghostty", "%42");

        assert!(
            result.is_ok(),
            "navigate_to_pane should succeed when xdotool finds the window"
        );

        let cmds = platform.recorded_commands();

        // First command: xdotool search --class ghostty
        assert!(
            cmds.iter().any(|(prog, args)| {
                prog == "xdotool"
                    && args.contains(&"search".to_string())
                    && args.contains(&"--class".to_string())
                    && args.contains(&"ghostty".to_string())
            }),
            "navigate_to_pane should run 'xdotool search --class ghostty'; got: {:?}",
            cmds
        );

        // Second command: xdotool windowactivate <id>
        assert!(
            cmds.iter().any(|(prog, args)| {
                prog == "xdotool"
                    && args.contains(&"windowactivate".to_string())
                    && args.contains(&"12345".to_string())
            }),
            "navigate_to_pane should run 'xdotool windowactivate 12345'; got: {:?}",
            cmds
        );
    }

    // -----------------------------------------------------------------------
    // cla-tc1r: navigate_to_pane — tmux focus commands are issued after window
    // activation (the focus_tmux_pane path).
    // -----------------------------------------------------------------------

    // @spec PLAT-LINUX-016
    #[test]
    fn navigate_to_pane_issues_tmux_focus_after_window_activation() {
        let runner = ScriptedCommandRunner::new(vec![
            Ok("99999\n".to_string()), // xdotool search --class ghostty
        ]);

        let platform = LinuxPlatform::with_command_runner(Box::new(runner));
        let _ = platform.navigate_to_pane("Ghostty", "%42");

        let cmds = platform.recorded_commands();

        // There should be a tmux command after the xdotool windowactivate command.
        let windowactivate_pos = cmds
            .iter()
            .position(|(prog, args)| {
                prog == "xdotool" && args.contains(&"windowactivate".to_string())
            })
            .expect("xdotool windowactivate should appear in the command log");

        let tmux_after_activate = cmds[windowactivate_pos..]
            .iter()
            .any(|(prog, _)| prog == "tmux");

        assert!(
            tmux_after_activate,
            "a tmux focus command should be issued after 'xdotool windowactivate'; commands: {:?}",
            cmds
        );
    }

    // -----------------------------------------------------------------------
    // cla-tc1r: navigate_to_pane — failure when xdotool finds no window
    //
    // When xdotool search returns empty output (no matching window), navigate_to_pane
    // should return an error.
    // -----------------------------------------------------------------------

    // @spec PLAT-LINUX-012
    #[test]
    fn navigate_to_pane_returns_error_when_xdotool_finds_no_window() {
        // xdotool search returns empty output — no window found.
        let runner = ScriptedCommandRunner::new(vec![
            Ok("\n".to_string()), // xdotool search --class ghostty → no results
        ]);

        let platform = LinuxPlatform::with_command_runner(Box::new(runner));
        let result = platform.navigate_to_pane("Ghostty", "%42");

        assert!(
            result.is_err(),
            "navigate_to_pane should return an error when xdotool finds no matching window"
        );
    }

    // -----------------------------------------------------------------------
    // cla-tc1r: navigate_to_pane uses WM_CLASS mapping (WezTerm)
    //
    // Ensures the terminal name → WM_CLASS mapping is applied before issuing
    // the xdotool search command.
    // -----------------------------------------------------------------------

    // @spec PLAT-LINUX-013
    #[test]
    fn navigate_to_pane_wezterm_uses_reverse_dns_wm_class() {
        let runner = ScriptedCommandRunner::new(vec![
            Ok("55555\n".to_string()), // xdotool search --class org.wezfurlong.wezterm
        ]);

        let platform = LinuxPlatform::with_command_runner(Box::new(runner));
        let _ = platform.navigate_to_pane("WezTerm", "%10");

        let cmds = platform.recorded_commands();

        assert!(
            cmds.iter().any(|(prog, args)| {
                prog == "xdotool"
                    && args.contains(&"search".to_string())
                    && args.contains(&"--class".to_string())
                    && args.contains(&"org.wezfurlong.wezterm".to_string())
            }),
            "WezTerm should use WM_CLASS 'org.wezfurlong.wezterm'; got: {:?}",
            cmds
        );
    }
}
