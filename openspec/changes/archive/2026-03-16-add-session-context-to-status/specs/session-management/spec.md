## MODIFIED Requirements

### Requirement: Session data model
Each session object SHALL contain the following fields from the hook payload: `session_id`, `transcript_path`, `cwd`, `permission_mode`, and the optional `tmux_pane` from the CLI argument. Additionally, each session SHALL contain a `current_state` field representing the session's last-known activity state. For sessions discovered via process discovery, `permission_mode` SHALL be populated by parsing the transcript file contents. Each session SHALL also contain an optional `last_lines` field that, when populated, contains the last 5 valid JSON lines from the session's transcript file. Each session SHALL also contain optional `branch`, `tmux_session_name`, and `tmux_window_name` fields that provide context about the session's git branch and tmux location.

#### Scenario: Full session payload
- **WHEN** a session is added with all hook fields present and a valid tmux pane in a git repository
- **THEN** the stored session contains `session_id`, `transcript_path`, `cwd`, `permission_mode`, `tmux_pane`, `current_state`, `last_lines`, `branch`, `tmux_session_name`, and `tmux_window_name`

#### Scenario: Session added via hook has active state
- **WHEN** a session is added via `POST /session-add`
- **THEN** the session's `current_state` SHALL be `active`

#### Scenario: Session discovered via process discovery
- **WHEN** a session is discovered at startup via process discovery with a valid transcript file
- **THEN** the stored session's `permission_mode` SHALL be populated from the transcript file's most recent `permissionMode` value

#### Scenario: Discovered session with no permission mode in transcript
- **WHEN** a session is discovered at startup via process discovery and the transcript file contains no `permissionMode` value
- **THEN** the stored session's `permission_mode` SHALL be `None`

### Requirement: Query active sessions via REST API
The system SHALL accept `GET /status` requests to return all active sessions, including their current state, last 5 transcript lines, and session context (branch, tmux session name, tmux window name).

#### Scenario: Sessions exist
- **WHEN** a `GET /status` request is received and there are active sessions
- **THEN** the daemon SHALL respond with `200 OK` and a JSON body `{"claudes": [...]}` containing session objects with at least `session_id`, `tmux_pane`, `current_state`, `last_lines`, `branch`, `tmux_session_name`, and `tmux_window_name` fields
- **AND** each session's `last_lines` SHALL contain up to 5 parsed JSON values from the tail of its transcript file, or `null` if the transcript is unavailable

#### Scenario: No active sessions
- **WHEN** a `GET /status` request is received and there are no active sessions
- **THEN** the daemon responds with `200 OK` and a JSON body `{"claudes": []}`

#### Scenario: Session with missing transcript file
- **WHEN** a `GET /status` request is received and a session's `transcript_path` points to a non-existent file
- **THEN** that session's `last_lines` SHALL be `null`
