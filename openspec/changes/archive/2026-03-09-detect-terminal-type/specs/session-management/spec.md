## MODIFIED Requirements

### Requirement: Session add resolves terminal app
When a session is added via the CLI, the system SHALL use `get_terminal_app()` which tries auto-detection first and falls back to config/env settings. For tmux sessions, `terminal_app` is set to `"tmux"` for focus routing, but the resolved terminal from `get_terminal_app()` is used when activating the terminal window.

#### Scenario: Non-tmux session add uses auto-detected terminal
- **WHEN** a `session-add` command is received without a tmux pane
- **AND** the process is running inside Ghostty (with `GHOSTTY_RESOURCES_DIR` set)
- **THEN** the session's `terminal_app` SHALL be set to `"Ghostty"`

#### Scenario: Tmux session add uses fallback terminal for activation
- **WHEN** a `session-add` command is received with a tmux pane ID
- **THEN** the session's `terminal_app` SHALL be set to `"tmux"` for focus routing
- **AND** `get_terminal_app()` SHALL be used to determine which terminal app to activate (trying auto-detection first, then falling back to `CLAUDEWATCH_TERMINAL` or config file)

### Requirement: Process discovery uses auto-detection for non-tmux sessions
When discovering pre-existing Claude sessions at startup, the system SHALL use auto-detection for sessions that are not associated with a tmux pane.

#### Scenario: Discovered non-tmux session gets detected terminal
- **WHEN** the daemon starts and discovers a Claude process not in any tmux pane
- **AND** the environment has terminal-identifying variables set
- **THEN** the discovered session's `terminal_app` SHALL be set to the auto-detected terminal name
