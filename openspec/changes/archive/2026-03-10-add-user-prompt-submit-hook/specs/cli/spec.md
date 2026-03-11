## ADDED Requirements

### Requirement: state-active subcommand reads hook JSON and sets session active
The `state-active` subcommand SHALL read the Claude Code hook JSON payload from stdin, extract the `session_id`, and POST `{ session_id, state: "active" }` to the daemon's `/state-update` endpoint.

#### Scenario: Successful state-active
- **WHEN** user runs `claudewatch state-active` and pipes valid hook JSON to stdin
- **THEN** the CLI reads the JSON, extracts `session_id`, and POSTs `{ session_id: "<id>", state: "active" }` to `http://127.0.0.1:{port}/state-update`

#### Scenario: Daemon not running
- **WHEN** user runs `claudewatch state-active` but the daemon is not running
- **THEN** the CLI exits with a non-zero code and prints a connection error to stderr

## MODIFIED Requirements

### Requirement: CLI parses subcommands
The system SHALL provide the following subcommands: `start`, `session-add`, `session-remove`, `state-active`.

#### Scenario: Start subcommand
- **WHEN** user runs `claudewatch start`
- **THEN** the daemon process starts

#### Scenario: Unknown subcommand
- **WHEN** user runs `claudewatch foo`
- **THEN** the program exits with a non-zero code and prints usage help to stderr
