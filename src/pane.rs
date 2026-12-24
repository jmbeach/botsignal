//! Pane reading: capture a session's tmux pane and classify what Claude Code
//! shows there into a state and a permission mode.
//!
//! Classification is a pure function over captured text, so it is tested
//! directly against real captures (`tests/fixtures/pane/`). The rules key on
//! fixed strings and shapes Claude Code draws for the user: dialog footers,
//! the `esc to interrupt` hint, and the spinner line.

use std::time::Duration;

use crate::tmux::CommandRunner;

/// How long a capture may run before it is killed and the reading is
/// unreadable.
pub const CAPTURE_TIMEOUT: Duration = Duration::from_secs(1);

/// How many lines, counted from the bottom once blank lines there are
/// dropped, make up the window that is classified.
pub const WINDOW_LINES: usize = 40;

const SPINNER_GLYPHS: [char; 6] = ['·', '✢', '✳', '✶', '✻', '✽'];

/// Status-bar phrases and the `permission_mode` value hooks report for each.
const MODE_PHRASES: [(&str, &str); 5] = [
    ("manual mode on", "default"),
    ("accept edits on", "acceptEdits"),
    ("plan mode on", "plan"),
    ("auto mode on", "auto"),
    ("bypass permissions on", "bypassPermissions"),
];

/// What a readable pane shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Classification {
    /// One of session-state's values: `active`, `idle`, `waiting_for_user`,
    /// `waiting_for_permission`.
    pub state: &'static str,
    /// The permission mode the status bar shows, when it shows one.
    pub permission_mode: Option<&'static str>,
}

/// Why a pane reading is unreadable (PANE-005).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnreadableReason {
    /// The pane id is not `%<digits>`; tmux was not run.
    InvalidPaneId,
    /// The capture command could not be started (tmux missing, for example).
    FailedToStart,
    /// The capture command exited non-zero (the pane is gone, for example).
    ExitedNonZero,
    /// The capture did not finish within `CAPTURE_TIMEOUT`.
    TimedOut,
}

impl UnreadableReason {
    pub fn as_str(self) -> &'static str {
        match self {
            UnreadableReason::InvalidPaneId => "invalid pane id",
            UnreadableReason::FailedToStart => "capture failed to start",
            UnreadableReason::ExitedNonZero => "capture exited non-zero",
            UnreadableReason::TimedOut => "capture timed out",
        }
    }
}

/// The result of reading a pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaneReading {
    Readable(Classification),
    Unreadable(UnreadableReason),
}

impl PaneReading {
    pub fn state(&self) -> Option<&'static str> {
        match self {
            PaneReading::Readable(c) => Some(c.state),
            PaneReading::Unreadable(_) => None,
        }
    }

    pub fn permission_mode(&self) -> Option<&'static str> {
        match self {
            PaneReading::Readable(c) => c.permission_mode,
            PaneReading::Unreadable(_) => None,
        }
    }
}

/// Capture a pane's visible screen and classify it.
// @spec PANE-001, PANE-003, PANE-004, PANE-005
pub fn read_pane(pane_id: &str, runner: &dyn CommandRunner) -> PaneReading {
    if crate::tmux::validate_pane_id(pane_id).is_err() {
        return PaneReading::Unreadable(UnreadableReason::InvalidPaneId);
    }
    let output = match runner.run_with_output_timeout(
        "tmux",
        &["capture-pane", "-p", "-J", "-t", pane_id],
        CAPTURE_TIMEOUT,
    ) {
        Ok(output) => output,
        Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {
            return PaneReading::Unreadable(UnreadableReason::TimedOut);
        }
        Err(_) => return PaneReading::Unreadable(UnreadableReason::FailedToStart),
    };
    if !output.status.success() {
        return PaneReading::Unreadable(UnreadableReason::ExitedNonZero);
    }
    PaneReading::Readable(classify(&String::from_utf8_lossy(&output.stdout)))
}

/// Classify captured pane text.
// @spec PANE-002, PANE-006, PANE-007, PANE-008, PANE-009, PANE-010, PANE-011, PANE-012, PANE-013, PANE-014, PANE-015, PANE-016, PANE-017, PANE-020, PANE-021
pub fn classify(capture: &str) -> Classification {
    let window = Window::new(capture);
    Classification {
        state: window.state(),
        permission_mode: window.permission_mode(),
    }
}

/// The normalized bottom of a capture and its landmarks.
struct Window<'a> {
    lines: Vec<&'a str>,
    /// Indexes of rule lines, top to bottom.
    rules: Vec<usize>,
}

impl<'a> Window<'a> {
    fn new(capture: &'a str) -> Self {
        let mut lines: Vec<&str> = capture.lines().map(str::trim_end).collect();
        while lines.last().is_some_and(|l| l.is_empty()) {
            lines.pop();
        }
        let start = lines.len().saturating_sub(WINDOW_LINES);
        let lines = lines.split_off(start);
        let rules = lines
            .iter()
            .enumerate()
            .filter(|(_, l)| is_rule_line(l))
            .map(|(i, _)| i)
            .collect();
        Window { lines, rules }
    }

    fn footer(&self) -> &str {
        self.lines.last().copied().unwrap_or("")
    }

    /// Every line below the last rule line.
    fn bottom_region(&self) -> &[&'a str] {
        match self.rules.last() {
            Some(&last) => &self.lines[last + 1..],
            None => &[],
        }
    }

    /// The first line of the last paragraph above the input box (or above
    /// the only rule line, or anywhere when there is none).
    fn latest_block_first_line(&self) -> Option<&'a str> {
        let limit = match self.rules.len() {
            0 => self.lines.len(),
            1 => self.rules[0],
            n => self.rules[n - 2],
        };
        let above = &self.lines[..limit];
        let is_text = |l: &&str| !l.is_empty() && !is_rule_line(l);
        let end = above.iter().rposition(is_text)? + 1;
        let start = above[..end]
            .iter()
            .rposition(|l| !is_text(l))
            .map_or(0, |i| i + 1);
        Some(above[start])
    }

    fn state(&self) -> &'static str {
        let footer = self.footer();
        let bottom = self.bottom_region();
        let cancellable = footer.contains("esc to cancel");

        // Dialogs replace the input box and status bar, so they come first.
        if cancellable && footer.contains("enter to select") {
            return "waiting_for_user";
        }
        if cancellable
            && bottom
                .iter()
                .any(|l| l.trim() == "Would you like to proceed?")
        {
            return "waiting_for_user";
        }
        if cancellable
            && bottom.iter().any(|l| {
                let l = l.trim();
                l.starts_with("Do you want to") && l.ends_with('?')
            })
        {
            return "waiting_for_permission";
        }

        if bottom.iter().any(|l| l.contains("esc to interrupt")) {
            return "active";
        }
        if let Some(first) = self.latest_block_first_line() {
            let first = first.trim_start();
            if is_spinner_line(first) || is_background_agent_line(first) {
                return "active";
            }
        }
        "idle"
    }

    fn permission_mode(&self) -> Option<&'static str> {
        self.bottom_region().iter().rev().find_map(|line| {
            MODE_PHRASES
                .iter()
                .find(|(phrase, _)| line.contains(phrase))
                .map(|(_, mode)| *mode)
        })
    }
}

/// A non-empty line made only of `─` once surrounding whitespace is removed.
fn is_rule_line(line: &str) -> bool {
    let t = line.trim();
    !t.is_empty() && t.chars().all(|c| c == '─')
}

fn starts_with_glyph(line: &str) -> Option<&str> {
    let mut chars = line.chars();
    let first = chars.next()?;
    SPINNER_GLYPHS.contains(&first).then_some(chars.as_str())
}

/// A glyph, one or more spaces, then text where a letter is directly
/// followed by `…`.
fn is_spinner_line(line: &str) -> bool {
    let Some(rest) = starts_with_glyph(line) else {
        return false;
    };
    let text = rest.trim_start_matches(' ');
    if text.len() == rest.len() {
        return false;
    }
    let chars: Vec<char> = text.chars().collect();
    chars
        .windows(2)
        .any(|w| w[0].is_alphabetic() && w[1] == '…')
}

/// A glyph-led line mentioning a background agent.
fn is_background_agent_line(line: &str) -> bool {
    starts_with_glyph(line).is_some() && line.contains("background agent")
}
