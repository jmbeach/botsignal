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
The system SHALL accept `POST /session-remove` requests to deregister a Claude session.

#### Scenario: Successful session remove
- **WHEN** a `POST /session-remove` request is received with a JSON body containing `session_id`
- **THEN** the daemon removes the session from its internal state and responds with `200 OK`

#### Scenario: Remove non-existent session
- **WHEN** a `POST /session-remove` request is received with a `session_id` that does not exist
- **THEN** the daemon responds with `200 OK` (idempotent)

### Requirement: Query active sessions via REST API
The system SHALL accept `GET /status` requests to return all active sessions.

#### Scenario: Sessions exist
- **WHEN** a `GET /status` request is received and there are active sessions
- **THEN** the daemon responds with `200 OK` and a JSON body `{"claudes": [...]}` containing session objects with at least `session_id` and `tmux_pane` fields

#### Scenario: No active sessions
- **WHEN** a `GET /status` request is received and there are no active sessions
- **THEN** the daemon responds with `200 OK` and a JSON body `{"claudes": []}`

### Requirement: Session data model
Each session object SHALL contain the following fields from the hook payload: `session_id`, `transcript_path`, `cwd`, `permission_mode`, and the optional `tmux_pane` from the CLI argument.

#### Scenario: Full session payload
- **WHEN** a session is added with all hook fields present
- **THEN** the stored session contains `session_id`, `transcript_path`, `cwd`, `permission_mode`, and `tmux_pane`
