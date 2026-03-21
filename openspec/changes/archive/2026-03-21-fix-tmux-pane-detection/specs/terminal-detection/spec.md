## REMOVED Requirements

### Requirement: Tmux pane command-name scanning
**Reason**: `scan_tmux_panes()` detected Claude sessions in tmux by matching `pane_current_command == "claude"`, but the Claude CLI sometimes reports its version string as the process name, causing missed detections. This code path is redundant with the more reliable process-based discovery in `discover_sessions()`.
**Migration**: All tmux pane detection is now handled by `discover_sessions()`, which uses sysinfo process enumeration + `build_pane_pid_map()` parent PID correlation. No API or behavioral changes for consumers — sessions are still detected with tmux pane context intact.

## ADDED Requirements

### Requirement: Unified session discovery at startup
The daemon SHALL use `discover_sessions()` as the sole mechanism for detecting Claude sessions at startup. The system SHALL NOT use tmux `pane_current_command` string matching for session detection.

#### Scenario: Claude session detected in tmux pane at startup
- **WHEN** the daemon starts up
- **AND** a Claude process is running inside a tmux pane
- **THEN** `discover_sessions()` SHALL detect the session by matching the Claude process's parent PID to the pane's shell PID via `build_pane_pid_map()`
- **AND** the session SHALL include the correct `tmux_pane`, `tmux_session_name`, and `tmux_window_name`

#### Scenario: Claude CLI reports version string as process name
- **WHEN** the daemon starts up
- **AND** a Claude CLI process is running but reports its version string (e.g. `"2.1.76"`) as the tmux `pane_current_command`
- **THEN** the session SHALL still be detected because `discover_sessions()` uses OS-level process inspection rather than tmux command name matching

#### Scenario: No Claude sessions running
- **WHEN** the daemon starts up
- **AND** no Claude processes are running in any tmux panes
- **THEN** `discover_sessions()` SHALL return an empty list for tmux-based sessions
