## ADDED Requirements

### Requirement: Daemon starts an HTTP server
The system SHALL start an HTTP server bound to a configurable address (default `127.0.0.1`) and configurable port (default `3456`) when the user runs `claudewatch start`. The server SHALL require bearer token authentication on all endpoints.

#### Scenario: Default startup
- **WHEN** user runs `claudewatch start` without specifying a port or bind address
- **THEN** the daemon starts listening on `127.0.0.1:3456` with authentication enabled

#### Scenario: Custom port via environment variable
- **WHEN** user runs `claudewatch start` with `CLAUDEWATCH_PORT=9999` set
- **THEN** the daemon starts listening on `127.0.0.1:9999`

#### Scenario: Port already in use
- **WHEN** the configured port is already bound by another process
- **THEN** the daemon exits with a non-zero exit code and prints an error message to stderr

#### Scenario: Custom bind address via config
- **WHEN** user sets `bind = "0.0.0.0"` in `settings.toml` and runs `claudewatch start`
- **THEN** the daemon starts listening on `0.0.0.0:3456`

#### Scenario: Custom bind address via environment variable
- **WHEN** user runs `claudewatch start` with `CLAUDEWATCH_BIND=0.0.0.0` set
- **THEN** the daemon starts listening on `0.0.0.0:3456`, overriding the config file value

### Requirement: Daemon scans tmux panes on startup
The system SHALL scan all tmux panes on startup to detect already-running Claude sessions.

#### Scenario: tmux is running with Claude sessions
- **WHEN** the daemon starts and tmux is running with panes whose current command is `claude`
- **THEN** the daemon adds each detected Claude pane as an active session in its internal state, recording the pane ID

#### Scenario: tmux is not available
- **WHEN** the daemon starts and tmux is not installed or not running
- **THEN** the daemon starts normally without any pre-populated sessions and logs a warning

#### Scenario: No Claude panes found
- **WHEN** the daemon starts and tmux is running but no panes are running `claude`
- **THEN** the daemon starts with an empty session list

### Requirement: Daemon shuts down gracefully
The system SHALL shut down gracefully when it receives SIGINT or SIGTERM.

#### Scenario: Graceful shutdown on SIGINT
- **WHEN** the daemon receives SIGINT (Ctrl+C)
- **THEN** the daemon stops accepting new connections, completes in-flight requests, and exits with code 0
