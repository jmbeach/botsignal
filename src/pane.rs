//! Pane reading: capture a session's tmux pane and classify what Claude Code
//! shows there into a state, a permission mode and a git branch.
//!
//! Classification is a pure function over captured text, so it is tested
//! directly against real captures (`tests/fixtures/pane/`). The rules key on
//! fixed strings and shapes Claude Code draws for the user: dialog footers,
//! the `esc to interrupt` hint, and the spinner line.

use std::path::Path;
use std::time::Duration;

use regex::Regex;

use crate::tmux::CommandRunner;

/// How long a capture may run before it is killed and the reading is
/// unreadable.
pub const CAPTURE_TIMEOUT: Duration = Duration::from_secs(1);

/// How many lines, counted from the bottom once blank lines there are
/// dropped, make up the window that is classified.
pub const WINDOW_LINES: usize = 40;

const SPINNER_GLYPHS: [char; 6] = ['·', '✢', '✳', '✶', '✻', '✽'];

/// Ends a line Claude Code cut to fit the pane.
const ELLIPSIS: char = '…';

/// Status-bar phrases and the `permission_mode` value hooks report for each.
const MODE_PHRASES: [(&str, &str); 5] = [
    ("manual mode on", "default"),
    ("accept edits on", "acceptEdits"),
    ("plan mode on", "plan"),
    ("auto mode on", "auto"),
    ("bypass permissions on", "bypassPermissions"),
];

/// What a readable pane shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Classification {
    /// One of the four session states, or `None` when the screen matches no
    /// rule (unrecognised, PANE-018).
    pub state: Option<&'static str>,
    /// The permission mode the status bar shows, when it shows one.
    pub permission_mode: Option<&'static str>,
    /// The git branch the status line shows, when it shows a whole one.
    pub branch: Option<String>,
}

/// Why a pane reading is unreadable (PANE-005).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnreadableReason {
    /// The pane id is not `%<digits>`; tmux was not run.
    InvalidPaneId,
    /// The capture command could not be started (tmux missing, for example),
    /// or its output could not be read.
    CaptureFailed,
    /// The capture command exited non-zero (the pane is gone, for example).
    ExitedNonZero,
    /// The capture did not finish within `CAPTURE_TIMEOUT`.
    TimedOut,
}

impl UnreadableReason {
    pub fn as_str(self) -> &'static str {
        match self {
            UnreadableReason::InvalidPaneId => "invalid pane id",
            UnreadableReason::CaptureFailed => "capture failed",
            UnreadableReason::ExitedNonZero => "capture exited non-zero",
            UnreadableReason::TimedOut => "capture timed out",
        }
    }
}

/// The result of reading a pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaneReading {
    Readable(Classification),
    Unreadable(UnreadableReason),
}

impl PaneReading {
    pub fn state(&self) -> Option<&'static str> {
        match self {
            PaneReading::Readable(c) => c.state,
            PaneReading::Unreadable(_) => None,
        }
    }

    pub fn permission_mode(&self) -> Option<&'static str> {
        match self {
            PaneReading::Readable(c) => c.permission_mode,
            PaneReading::Unreadable(_) => None,
        }
    }

    pub fn branch(&self) -> Option<&str> {
        match self {
            PaneReading::Readable(c) => c.branch.as_deref(),
            PaneReading::Unreadable(_) => None,
        }
    }
}

/// A branch symbol, whitespace, then a name that ends at whitespace or at a
/// character git does not allow in a branch name.
const DEFAULT_BRANCH_PATTERN: &str =
    r"[\u{E0A0}\u{E725}\u{F418}\u{F126}\u{2387}]\s+([^\s~^:?*\[\\]+)";

/// The regular expression that finds the git branch in a status line. Its
/// first capture group is the branch name.
#[derive(Debug, Clone)]
pub struct BranchPattern(Regex);

impl Default for BranchPattern {
    fn default() -> Self {
        Self(Regex::new(DEFAULT_BRANCH_PATTERN).expect("the default branch pattern is valid"))
    }
}

impl BranchPattern {
    /// The pattern the settings file at `config_path` sets, or the default when
    /// it sets none. One that can't be used is reported on stderr.
    // @spec PANE-025, PANE-026, PANE-027
    pub fn load(config_path: &Path) -> Self {
        let setting = crate::settings::load_settings(config_path).branch_pattern;
        let Some(pattern) = setting.filter(|p| !p.is_empty()) else {
            return Self::default();
        };
        Self::parse(&pattern).unwrap_or_else(|problem| {
            eprintln!("Warning: ignoring the branch_pattern setting, using the default: {problem}");
            Self::default()
        })
    }

    fn parse(pattern: &str) -> Result<Self, String> {
        let regex = Regex::new(pattern).map_err(|e| e.to_string())?;
        // The whole match is always a group, so a pattern with one of its own has two.
        if regex.captures_len() < 2 {
            return Err(format!(
                "{pattern:?} has no capture group for the branch name"
            ));
        }
        Ok(Self(regex))
    }

    /// The branch name in the first match on `line`: `None` when nothing
    /// matches, `Some(None)` when the match holds no whole name.
    fn find_in<'a>(&self, line: &'a str) -> Option<Option<&'a str>> {
        let found = self.0.captures(line)?;
        let name = found.get(1).filter(|name| {
            let cut_short =
                name.as_str().contains(ELLIPSIS) || line[name.end()..].starts_with(ELLIPSIS);
            !name.is_empty() && !cut_short
        });
        Some(name.map(|name| name.as_str()))
    }
}

/// Capture a pane's visible screen and classify it.
// @spec PANE-001, PANE-003, PANE-004, PANE-005
pub fn read_pane(
    pane_id: &str,
    runner: &dyn CommandRunner,
    branch_pattern: &BranchPattern,
) -> PaneReading {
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
        Err(_) => return PaneReading::Unreadable(UnreadableReason::CaptureFailed),
    };
    if !output.status.success() {
        return PaneReading::Unreadable(UnreadableReason::ExitedNonZero);
    }
    PaneReading::Readable(classify(
        &String::from_utf8_lossy(&output.stdout),
        branch_pattern,
    ))
}

/// Classify captured pane text.
// @spec PANE-002, PANE-006, PANE-007, PANE-008, PANE-009, PANE-010, PANE-011, PANE-012, PANE-013, PANE-014, PANE-015, PANE-016, PANE-017, PANE-018, PANE-020, PANE-021, PANE-022, PANE-023, PANE-024
pub fn classify(capture: &str, branch_pattern: &BranchPattern) -> Classification {
    let window = Window::new(capture);
    Classification {
        state: window.state(),
        permission_mode: window.permission_mode(),
        branch: window.branch(branch_pattern),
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

    /// The upper rule line of the input box: the second-to-last rule line,
    /// when the first line below it is a prompt (`❯`, or `!` in shell mode).
    fn input_box_top(&self) -> Option<usize> {
        let n = self.rules.len();
        if n < 2 {
            return None;
        }
        let (top, bottom) = (self.rules[n - 2], self.rules[n - 1]);
        let first = self.lines[top + 1..bottom].first()?.trim_start();
        (first.starts_with('❯') || first.starts_with('!')).then_some(top)
    }

    /// The first line of the last paragraph above the input box (or above
    /// the last rule line when there is no input box, or anywhere when there
    /// is no rule line).
    fn latest_block_first_line(&self) -> Option<&'a str> {
        let limit = self
            .input_box_top()
            .or(self.rules.last().copied())
            .unwrap_or(self.lines.len());
        let above = &self.lines[..limit];
        let is_text = |l: &&str| !l.is_empty() && !is_rule_line(l);
        let end = above.iter().rposition(is_text)? + 1;
        let start = above[..end]
            .iter()
            .rposition(|l| !is_text(l))
            .map_or(0, |i| i + 1);
        Some(above[start])
    }

    fn state(&self) -> Option<&'static str> {
        let footer = self.footer();
        let bottom = self.bottom_region();
        let cancellable = footer.contains("esc to cancel");

        // Dialogs replace the input box and status bar, so they come first.
        if cancellable && footer.contains("enter to select") {
            return Some("waiting_for_user");
        }
        if cancellable
            && bottom
                .iter()
                .any(|l| l.trim() == "Would you like to proceed?")
        {
            return Some("waiting_for_user");
        }
        if cancellable && has_permission_question(bottom) {
            return Some("waiting_for_permission");
        }

        if bottom.iter().any(|l| l.contains("esc to interrupt")) {
            return Some("active");
        }
        if let Some(first) = self.latest_block_first_line() {
            let first = first.trim_start();
            if is_spinner_line(first) || is_background_agent_line(first) {
                return Some("active");
            }
        }
        // `idle` needs the input box Claude Code draws while it waits for a
        // prompt; anything else is unrecognised.
        (self.input_box_top().is_some() && !cancellable).then_some("idle")
    }

    fn permission_mode(&self) -> Option<&'static str> {
        self.bottom_region().iter().rev().find_map(|line| {
            MODE_PHRASES
                .iter()
                .find(|(phrase, _)| line.contains(phrase))
                .map(|(_, mode)| *mode)
        })
    }

    /// The branch in the status line, which is drawn first in the bottom
    /// region. Without an input box that region is a dialog.
    fn branch(&self, pattern: &BranchPattern) -> Option<String> {
        self.input_box_top()?;
        self.bottom_region()
            .iter()
            .find_map(|line| pattern.find_in(line))?
            .map(str::to_string)
    }
}

/// A horizontal rule once surrounding whitespace is removed: only `─`, or
/// three or more `─`, a space, a label with no `─`, a space and more `─` (the
/// input box's top border after `/rename`).
fn is_rule_line(line: &str) -> bool {
    let t = line.trim();
    if t.is_empty() {
        return false;
    }
    if t.chars().all(|c| c == '─') {
        return true;
    }
    let lead = t.chars().take_while(|&c| c == '─').count();
    let rest = t.trim_start_matches('─');
    let label_and_space = rest.trim_end_matches('─');
    let trail = rest.chars().count() - label_and_space.chars().count();
    let Some(label) = label_and_space
        .strip_prefix(' ')
        .and_then(|l| l.strip_suffix(' '))
    else {
        return false;
    };
    lead >= 3 && trail >= 1 && !label.is_empty() && !label.contains('─')
}

/// A line beginning `Do you want to`, joined with the lines directly below it
/// up to the first ending in `?`, stopping at a blank or option line.
fn has_permission_question(bottom: &[&str]) -> bool {
    bottom.iter().enumerate().any(|(i, line)| {
        if !line.trim().starts_with("Do you want to") {
            return false;
        }
        for (j, l) in bottom[i..].iter().enumerate() {
            let t = l.trim();
            if j > 0 && (t.is_empty() || is_option_line(t)) {
                return false;
            }
            if t.ends_with('?') {
                return true;
            }
        }
        false
    })
}

/// A dialog option: after any `❯` and whitespace, a digit followed by `.`.
fn is_option_line(trimmed: &str) -> bool {
    let rest = trimmed.trim_start_matches('❯').trim_start();
    let mut chars = rest.chars();
    matches!((chars.next(), chars.next()), (Some(d), Some('.')) if d.is_ascii_digit())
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
