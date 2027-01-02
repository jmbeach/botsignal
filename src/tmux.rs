use std::collections::HashMap;
use std::process::Command;

/// Validate that a tmux pane ID matches the expected `%<digits>` pattern.
/// Returns an error if the format is invalid.
// @spec PLAT-TMUX-001
pub fn validate_pane_id(pane_id: &str) -> Result<(), std::io::Error> {
    if pane_id.starts_with('%')
        && pane_id.len() > 1
        && pane_id[1..].chars().all(|c| c.is_ascii_digit())
    {
        Ok(())
    } else {
        Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!(
                "invalid tmux pane ID '{}': expected format %<digits>",
                pane_id
            ),
        ))
    }
}

/// Validate that an app name is safe to pass to `open -a`.
/// Rejects empty names and names starting with `-` (which could be interpreted as flags).
// @spec PLAT-TMUX-002
pub fn validate_app_name(app_name: &str) -> Result<(), std::io::Error> {
    if app_name.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "app name cannot be empty",
        ));
    }
    if app_name.starts_with('-') {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("app name '{}' must not start with '-'", app_name),
        ));
    }
    Ok(())
}

/// Resolved tmux context for a pane (session name and optional window name).
#[derive(Debug, Clone)]
pub struct TmuxContext {
    pub session_name: String,
    pub window_name: String,
}

/// Resolve the tmux session name and window name for a given pane ID.
/// Returns `None` if tmux is unavailable, the command fails, or the pane ID is invalid.
// @spec PLAT-TMUX-007
pub fn resolve_tmux_context(pane_id: &str) -> Option<TmuxContext> {
    if validate_pane_id(pane_id).is_err() {
        return None;
    }
    let output = Command::new("tmux")
        .args([
            "display-message",
            "-p",
            "-t",
            pane_id,
            "#{session_name} #{window_name}",
        ])
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let trimmed = stdout.trim();
    let (session_name, window_name) = trimmed.split_once(' ')?;

    if session_name.is_empty() {
        return None;
    }

    Some(TmuxContext {
        session_name: session_name.to_string(),
        window_name: window_name.to_string(),
    })
}

/// Build a map from pane shell PID to pane ID for all tmux panes.
/// A Claude process whose parent PID matches a pane's shell PID is running in that pane.
/// Returns an empty map if tmux is not available.
// @spec PLAT-TMUX-008
pub fn build_pane_pid_map() -> HashMap<u32, String> {
    let output = match Command::new("tmux")
        .args(["list-panes", "-a", "-F", "#{pane_id} #{pane_pid}"])
        .output()
    {
        Ok(o) => o,
        Err(_) => return HashMap::new(),
    };

    if !output.status.success() {
        return HashMap::new();
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout
        .lines()
        .filter_map(|line| {
            let (pane_id, pid_str) = line.split_once(' ')?;
            let pid: u32 = pid_str.parse().ok()?;
            Some((pid, pane_id.to_string()))
        })
        .collect()
}

/// Trait for running shell commands, mockable in tests.
// @spec PLAT-TMUX-006, PLAT-TMUX-009
pub trait CommandRunner: Send + Sync {
    fn run(&self, program: &str, args: &[&str]) -> Result<(), std::io::Error>;
    fn run_with_output(
        &self,
        program: &str,
        args: &[&str],
    ) -> Result<std::process::Output, std::io::Error>;

    /// Like `run_with_output`, but a command still running after `timeout` is
    /// killed and reported as an `ErrorKind::TimedOut` error.
    ///
    /// The default ignores the timeout and delegates to `run_with_output`,
    /// which is right for fakes that return at once.
    fn run_with_output_timeout(
        &self,
        program: &str,
        args: &[&str],
        _timeout: std::time::Duration,
    ) -> Result<std::process::Output, std::io::Error> {
        self.run_with_output(program, args)
    }
}

/// Real command runner that executes via std::process::Command.
pub struct RealCommandRunner;

impl CommandRunner for RealCommandRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<(), std::io::Error> {
        let status = Command::new(program)
            .args(args)
            .status()
            .map_err(|e| std::io::Error::new(e.kind(), format!("could not run {program}: {e}")))?;
        if !status.success() {
            return Err(std::io::Error::other(format!(
                "{} {:?} failed",
                program, args
            )));
        }
        Ok(())
    }

    fn run_with_output(
        &self,
        program: &str,
        args: &[&str],
    ) -> Result<std::process::Output, std::io::Error> {
        Command::new(program).args(args).output()
    }

    // @spec PLAT-TMUX-009
    fn run_with_output_timeout(
        &self,
        program: &str,
        args: &[&str],
        timeout: std::time::Duration,
    ) -> Result<std::process::Output, std::io::Error> {
        use std::io::Read;
        use std::process::Stdio;
        use std::time::Instant;

        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;

        // Drain both pipes on their own threads so a chatty command can't
        // block on a full pipe while we wait. Each reader sends its buffer
        // when its pipe closes; a reader still blocked at the deadline (a
        // descendant holding the pipe open) is left to finish on its own.
        let drain = |pipe: Option<Box<dyn Read + Send>>| {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let read = match pipe {
                    Some(mut p) => p.read_to_end(&mut buf).map(|_| buf),
                    None => Ok(buf),
                };
                let _ = tx.send(read);
            });
            rx
        };
        let stdout = drain(
            child
                .stdout
                .take()
                .map(|p| Box::new(p) as Box<dyn Read + Send>),
        );
        let stderr = drain(
            child
                .stderr
                .take()
                .map(|p| Box::new(p) as Box<dyn Read + Send>),
        );

        let timed_out = || {
            std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                format!("{} {:?} timed out after {:?}", program, args, timeout),
            )
        };
        let deadline = Instant::now() + timeout;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {}
                Err(e) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(e);
                }
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err(timed_out());
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };

        // The process has exited; its output still has to arrive in time.
        let remaining = || deadline.saturating_duration_since(Instant::now());
        // A read that failed is reported, not passed on as partial output.
        let stdout = stdout
            .recv_timeout(remaining())
            .map_err(|_| timed_out())??;
        let stderr = stderr
            .recv_timeout(remaining())
            .map_err(|_| timed_out())??;
        Ok(std::process::Output {
            status,
            stdout,
            stderr,
        })
    }
}

/// No-op command runner that does nothing (for tests).
pub struct NoopCommandRunner;

impl CommandRunner for NoopCommandRunner {
    fn run(&self, _program: &str, _args: &[&str]) -> Result<(), std::io::Error> {
        Ok(())
    }

    fn run_with_output(
        &self,
        _program: &str,
        _args: &[&str],
    ) -> Result<std::process::Output, std::io::Error> {
        Ok(std::process::Output {
            status: std::process::ExitStatus::default(),
            stdout: Vec::new(),
            stderr: Vec::new(),
        })
    }
}

/// Focus a specific tmux pane by switching to its session, selecting its window, then the pane.
/// Runs `tmux switch-client -t <pane_id>`, `tmux select-window -t <pane_id>`,
/// and `tmux select-pane -t <pane_id>`.
/// Returns an error if the pane ID format is invalid.
// @spec PLAT-TMUX-003
pub fn focus_tmux_pane(pane_id: &str, runner: &dyn CommandRunner) -> Result<(), std::io::Error> {
    validate_pane_id(pane_id)?;
    // switch-client changes the current client to the session containing the target pane
    runner.run("tmux", &["switch-client", "-t", pane_id])?;
    runner.run("tmux", &["select-window", "-t", pane_id])?;
    runner.run("tmux", &["select-pane", "-t", pane_id])?;
    Ok(())
}

/// Check whether a tmux pane is fully focused: session attached, window active, pane active.
/// Returns false on any error (fail-open).
// @spec PLAT-TMUX-004, PLAT-TMUX-005
pub fn is_pane_focused(pane_id: &str, runner: &dyn CommandRunner) -> bool {
    if validate_pane_id(pane_id).is_err() {
        return false;
    }
    let output = match runner.run_with_output(
        "tmux",
        &[
            "display-message",
            "-p",
            "-t",
            pane_id,
            "#{session_attached} #{window_active} #{pane_active}",
        ],
    ) {
        Ok(o) => o,
        Err(_) => return false,
    };
    if !output.status.success() {
        return false;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parts: Vec<&str> = stdout.split_whitespace().collect();
    parts.len() == 3 && parts[0] == "1" && parts[1] == "1" && parts[2] == "1"
}
