## MODIFIED Requirements

### Requirement: Daemon scans tmux panes on startup
The system SHALL scan all tmux panes on startup to detect already-running Claude sessions. The system SHALL also run process-based discovery to find Claude instances that may not be in tmux, merging both sets of discovered sessions into the initial state.

#### Scenario: tmux is running with Claude sessions
- **WHEN** the daemon starts and tmux is running with panes whose current command is `claude`
- **THEN** the daemon adds each detected Claude pane as an active session in its internal state, recording the pane ID

#### Scenario: tmux is not available
- **WHEN** the daemon starts and tmux is not installed or not running
- **THEN** the daemon starts normally without any tmux-populated sessions and logs a warning

#### Scenario: No Claude panes found
- **WHEN** the daemon starts and tmux is running but no panes are running `claude`
- **THEN** the daemon starts with no tmux-discovered sessions

#### Scenario: Process discovery finds pre-existing sessions
- **WHEN** the daemon starts and process discovery finds Claude processes with matching session files
- **THEN** the daemon adds each discovered session to its internal state with real session IDs and metadata

#### Scenario: Process discovery finds no sessions
- **WHEN** the daemon starts and process discovery finds no matching Claude processes or session files
- **THEN** the daemon starts normally with only tmux-discovered sessions (if any)

#### Scenario: Overlap between tmux scan and process discovery
- **WHEN** a Claude session is found by both tmux scan and process discovery
- **THEN** the process-discovered session (with real session ID and metadata) takes precedence over the tmux placeholder session
