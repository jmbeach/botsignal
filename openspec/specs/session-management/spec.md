## ADDED Requirements

### Requirement: Add a session via REST API
The system SHALL accept `POST /session-add` requests to register a new Claude session.

#### Scenario: Successful session add
- **WHEN** a `POST /session-add` request is received with a JSON body containing `session_id` and optional `tmux_pane`
- **THEN** the daemon stores the session keyed by `session_id` and responds with `200 OK`

#### Scenario: Duplicate session add
- **WHEN** a `POST /session-add` request is received with a `session_id` that already exists
- **THEN** the daemon updates the existing session's metadata and responds with `200 OK`

### Requirement: Remove a session via REST API
The system SHALL accept `POST /session-remove` requests to deregister a Claude session. Sessions MAY also be removed automatically by the stale session reaper when the backing process is no longer running.

#### Scenario: Successful session remove
- **WHEN** a `POST /session-remove` request is received with a JSON body containing `session_id`
- **THEN** the daemon removes the session from its internal state and responds with `200 OK`

#### Scenario: Remove non-existent session
- **WHEN** a `POST /session-remove` request is received with a `session_id` that does not exist
- **THEN** the daemon responds with `200 OK` (idempotent)

#### Scenario: Automatic removal of stale session
- **WHEN** the stale session reaper detects a session whose backing process is no longer running (after grace period)
- **THEN** the session is removed from internal state without requiring an API call

### Requirement: Query active sessions via REST API
The system SHALL accept `GET /status` requests to return all active sessions, including their current state and last 5 transcript lines.

#### Scenario: Sessions exist
- **WHEN** a `GET /status` request is received and there are active sessions
- **THEN** the daemon SHALL respond with `200 OK` and a JSON body `{"claudes": [...]}` containing session objects with at least `session_id`, `tmux_pane`, `current_state`, and `last_lines` fields
- **AND** each session's `last_lines` SHALL contain up to 5 parsed JSON values from the tail of its transcript file, or `null` if the transcript is unavailable

#### Scenario: No active sessions
- **WHEN** a `GET /status` request is received and there are no active sessions
- **THEN** the daemon responds with `200 OK` and a JSON body `{"claudes": []}`

#### Scenario: Session with missing transcript file
- **WHEN** a `GET /status` request is received and a session's `transcript_path` points to a non-existent file
- **THEN** that session's `last_lines` SHALL be `null`

### Requirement: Session data model
Each session object SHALL contain the following fields from the hook payload: `session_id`, `transcript_path`, `cwd`, `permission_mode`, `tmux_pane`, `terminal_app`, `current_state`, `last_updated`, and `last_lines`. The `last_updated` field SHALL be a UTC timestamp indicating when the session's state was last changed. The `last_lines` field, when populated, contains the last 5 valid JSON lines from the session's transcript file. For sessions discovered via process discovery, `permission_mode` SHALL be populated by parsing the transcript file contents, and `last_updated` SHALL be set to the transcript file's filesystem modification time.

#### Scenario: Full session payload
- **WHEN** a session is added with all hook fields present
- **THEN** the stored session contains `session_id`, `transcript_path`, `cwd`, `permission_mode`, `tmux_pane`, `terminal_app`, `current_state`, `last_updated`, and `last_lines`

#### Scenario: Session added via hook has active state and current timestamp
- **WHEN** a session is added via `POST /session-add`
- **THEN** the session's `current_state` SHALL be `active`
- **AND** the session's `last_updated` SHALL be set to the current UTC time

#### Scenario: Session discovered via process discovery
- **WHEN** a session is discovered at startup via process discovery with a valid transcript file
- **THEN** the stored session's `permission_mode` SHALL be populated from the transcript file's most recent `permissionMode` value
- **AND** the stored session's `last_updated` SHALL be set to the transcript file's filesystem modification time

#### Scenario: Discovered session with unreadable transcript
- **WHEN** a session is discovered at startup and the transcript file's modification time cannot be read
- **THEN** the stored session's `last_updated` SHALL be `None`

### Requirement: last_updated updates on hook events
The system SHALL update a session's `last_updated` timestamp to the current UTC time whenever a hook event modifies the session's state.

#### Scenario: Notify hook updates last_updated
- **WHEN** a `POST /notify` request is received for an existing session
- **THEN** the session's `last_updated` SHALL be updated to the current UTC time

#### Scenario: State update updates last_updated
- **WHEN** a `POST /state-update` request is received for an existing session
- **THEN** the session's `last_updated` SHALL be updated to the current UTC time

#### Scenario: last_updated exposed in status endpoint
- **WHEN** a `GET /status` request is received
- **THEN** each session object in the response SHALL include a `last_updated` field (which MAY be `null`)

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
