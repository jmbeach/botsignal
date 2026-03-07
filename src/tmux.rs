use crate::models::Session;
use std::process::Command;

/// Resolved tmux context for a pane (session name and optional window name).
#[derive(Debug, Clone)]
pub struct TmuxContext {
    pub session_name: String,
    pub window_name: String,
}

/// Resolve the tmux session name and window name for a given pane ID.
/// Returns `None` if tmux is unavailable or the command fails.
pub fn resolve_tmux_context(pane_id: &str) -> Option<TmuxContext> {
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

/// Scan tmux panes for running Claude sessions.
/// Returns an empty vec if tmux is not available.
pub fn scan_tmux_panes() -> Vec<Session> {
    let output = match Command::new("tmux")
        .args([
            "list-panes",
            "-a",
            "-F",
            "#{pane_id} #{pane_current_command}",
        ])
        .output()
    {
        Ok(o) => o,
        Err(_) => {
            eprintln!("Warning: tmux not available, skipping pane scan");
            return Vec::new();
        }
    };

    if !output.status.success() {
        eprintln!("Warning: tmux command failed, skipping pane scan");
        return Vec::new();
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout
        .lines()
        .filter_map(|line| {
            let (pane_id, cmd) = line.split_once(' ')?;
            if cmd == "claude" {
                Some(Session {
                    session_id: format!("tmux-{}", pane_id),
                    transcript_path: None,
                    cwd: None,
                    permission_mode: None,
                    tmux_pane: Some(pane_id.to_string()),
                })
            } else {
                None
            }
        })
        .collect()
}
