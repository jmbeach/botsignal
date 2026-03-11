## MODIFIED Requirements

### Requirement: Session data model
Each session object SHALL contain the following fields from the hook payload: `session_id`, `transcript_path`, `cwd`, `permission_mode`, and the optional `tmux_pane` from the CLI argument. Additionally, each session SHALL contain a `current_state` field representing the session's last-known activity state.

#### Scenario: Full session payload
- **WHEN** a session is added with all hook fields present
- **THEN** the stored session contains `session_id`, `transcript_path`, `cwd`, `permission_mode`, `tmux_pane`, and `current_state`

#### Scenario: Session added via hook has active state
- **WHEN** a session is added via `POST /session-add`
- **THEN** the session's `current_state` SHALL be `active`

### Requirement: Query active sessions via REST API
The system SHALL accept `GET /status` requests to return all active sessions, including their current state.

#### Scenario: Sessions exist
- **WHEN** a `GET /status` request is received and there are active sessions
- **THEN** the daemon responds with `200 OK` and a JSON body `{"claudes": [...]}` containing session objects with at least `session_id`, `tmux_pane`, and `current_state` fields

#### Scenario: No active sessions
- **WHEN** a `GET /status` request is received and there are no active sessions
- **THEN** the daemon responds with `200 OK` and a JSON body `{"claudes": []}`
