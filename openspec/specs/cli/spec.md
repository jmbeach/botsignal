## ADDED Requirements

### Requirement: CLI parses subcommands
The system SHALL provide the following subcommands: `start`, `session-add`, `session-remove`, `state-active`, `keygen`.

#### Scenario: Start subcommand
- **WHEN** user runs `claudewatch start`
- **THEN** the daemon process starts

#### Scenario: Unknown subcommand
- **WHEN** user runs `claudewatch foo`
- **THEN** the program exits with a non-zero code and prints usage help to stderr

### Requirement: session-add reads hook JSON from stdin
The `session-add` subcommand SHALL read the Claude Code hook JSON payload from stdin and POST it to the daemon's `/session-add` endpoint with the API key from the config file.

#### Scenario: Successful session-add
- **WHEN** user runs `claudewatch session-add %42` and pipes valid hook JSON to stdin
- **THEN** the CLI reads the JSON, attaches `tmux_pane: "%42"` from the CLI argument, reads the API key from `settings.toml`, and POSTs to `http://{bind}:{port}/session-add` with `Authorization: Bearer <api_key>` header

#### Scenario: Daemon not running
- **WHEN** user runs `claudewatch session-add %42` but the daemon is not running
- **THEN** the CLI exits with a non-zero code and prints a connection error to stderr

#### Scenario: No API key in config
- **WHEN** user runs `claudewatch session-add %42` but no `api_key` is in the config
- **THEN** the CLI exits with a non-zero code and prints an error message directing the user to start the daemon or run `claudewatch keygen`

### Requirement: session-remove reads hook JSON from stdin
The `session-remove` subcommand SHALL read the Claude Code hook JSON payload from stdin and POST it to the daemon's `/session-remove` endpoint with the API key from the config file.

#### Scenario: Successful session-remove
- **WHEN** user runs `claudewatch session-remove` and pipes valid hook JSON to stdin
- **THEN** the CLI reads the JSON, reads the API key from `settings.toml`, and POSTs `session_id` to `http://{bind}:{port}/session-remove` with `Authorization: Bearer <api_key>` header

### Requirement: state-active reads hook JSON and sets session active
The `state-active` subcommand SHALL read the Claude Code hook JSON payload from stdin, extract the `session_id`, and POST `{ session_id, state: "active" }` to the daemon's `/state-update` endpoint.

#### Scenario: Successful state-active
- **WHEN** user runs `claudewatch state-active` and pipes valid hook JSON to stdin
- **THEN** the CLI reads the JSON, extracts `session_id`, and POSTs `{ session_id: "<id>", state: "active" }` to `http://127.0.0.1:{port}/state-update`

#### Scenario: Daemon not running
- **WHEN** user runs `claudewatch state-active` but the daemon is not running
- **THEN** the CLI exits with a non-zero code and prints a connection error to stderr

### Requirement: CLI respects CLAUDEWATCH_PORT
All CLI subcommands that communicate with the daemon SHALL use the port from `CLAUDEWATCH_PORT` environment variable, defaulting to `3456`.

#### Scenario: Custom port
- **WHEN** `CLAUDEWATCH_PORT=9999` is set and user runs `claudewatch session-add %42`
- **THEN** the CLI POSTs to `http://127.0.0.1:9999/session-add`

### Requirement: CLI respects CLAUDEWATCH_BIND
All CLI subcommands that communicate with the daemon SHALL use the bind address from `CLAUDEWATCH_BIND` environment variable or config file, defaulting to `127.0.0.1`.

#### Scenario: Custom bind address
- **WHEN** `CLAUDEWATCH_BIND=192.168.1.100` is set and user runs `claudewatch session-add %42`
- **THEN** the CLI POSTs to `http://192.168.1.100:{port}/session-add`
