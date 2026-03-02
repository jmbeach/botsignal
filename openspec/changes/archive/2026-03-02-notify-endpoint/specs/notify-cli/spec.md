## ADDED Requirements

### Requirement: CLI notify command reads hook JSON from stdin and forwards to daemon
The `claudewatch notify` command SHALL read the Notification hook JSON payload from stdin, optionally accept a tmux pane ID argument, and forward the combined payload to the daemon's `/notify` endpoint.

#### Scenario: Successful notify with tmux pane
- **WHEN** the user runs `claudewatch notify %42` and provides valid Notification hook JSON on stdin
- **THEN** the CLI SHALL POST to `http://127.0.0.1:{port}/notify` with the hook fields plus `tmux_pane` set to "%42"
- **THEN** the CLI SHALL exit with code 0

#### Scenario: Successful notify without tmux pane
- **WHEN** the user runs `claudewatch notify` (no pane argument) and provides valid Notification hook JSON on stdin
- **THEN** the CLI SHALL POST to `/notify` without a `tmux_pane` field
- **THEN** the CLI SHALL exit with code 0

### Requirement: CLI handles daemon not running
The CLI SHALL handle the case where the daemon is not reachable.

#### Scenario: Daemon not running
- **WHEN** the CLI attempts to POST to `/notify` and the daemon is not running
- **THEN** the CLI SHALL print an error to stderr and exit with a non-zero exit code

### Requirement: CLI respects CLAUDEWATCH_PORT
The CLI `notify` command SHALL use the `CLAUDEWATCH_PORT` environment variable when set.

#### Scenario: Custom port
- **WHEN** `CLAUDEWATCH_PORT` is set to `9999`
- **THEN** the CLI SHALL POST to `http://127.0.0.1:9999/notify`
