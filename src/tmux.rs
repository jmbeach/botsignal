use crate::models::Session;
use std::process::Command;

/// Scan tmux panes for running Claude sessions.
/// Returns an empty vec if tmux is not available.
pub fn scan_tmux_panes() -> Vec<Session> {
    let output = match Command::new("tmux")
        .args(["list-panes", "-a", "-F", "#{pane_id} #{pane_current_command}"])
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
