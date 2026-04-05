## MODIFIED Requirements

### Requirement: Session state tracking
The system SHALL track the current activity state of each Claude Code session. Valid states are `active`, `idle`, `waiting_for_user`, `waiting_for_permission`, and `unknown`. The state SHALL be updated based on hook events received by the daemon. After each state mutation, the system SHALL emit a broadcast event to notify WebSocket subscribers of the change. For sessions discovered at startup, the state SHALL be inferred from the transcript JSONL file rather than defaulting to `null`. Each session SHALL also include a `pinned` boolean field (default `false`) that is exposed in all session serialization. When inferring state from a transcript, user messages with content exactly equal to `[Request interrupted by user]` (in either string or array content block format) SHALL be treated as indicating an `idle` session.

#### Scenario: New session starts as active
- **WHEN** a session is registered via `POST /session-add`
- **THEN** the session's `current_state` SHALL be set to `active`
- **AND** the session's `pinned` field SHALL be `false`
- **AND** a `SessionAdded` broadcast event SHALL be emitted

#### Scenario: Discovered session has inferred state
- **WHEN** a session is discovered via process scanning or tmux scanning at daemon startup
- **AND** the transcript JSONL file is available and parseable
- **THEN** the session's `current_state` SHALL be inferred from the last entries of the transcript file

#### Scenario: Discovered session with unparseable transcript defaults to active
- **WHEN** a session is discovered via process scanning at daemon startup
- **AND** the transcript JSONL file is empty, missing, or contains only malformed entries
- **THEN** the session's `current_state` SHALL be set to `active`

#### Scenario: Interrupted session is inferred as idle <!-- @spec SESSSTATE-004 -->
- **WHEN** the state inference function reads the transcript for a session
- **AND** the last meaningful entry is a user message with content exactly equal to `[Request interrupted by user]` (whether stored as a plain string or as an array content block with `type: "text"`)
- **THEN** the session's `current_state` SHALL be inferred as `idle`

### Requirement: State transitions from Stop hook
The system SHALL transition a session's state to `idle` when a Stop hook event is received for that session.

#### Scenario: Stop hook sets session to idle
- **WHEN** a `POST /notify` request is received with `notification_type: "stop"` for an existing session
- **THEN** the session's `current_state` SHALL be updated to `idle`
- **AND** a `StateChanged` broadcast event SHALL be emitted

### Requirement: State transitions from Notification hook
The system SHALL transition a session's state based on the notification type received.

#### Scenario: Permission notification sets waiting_for_permission
- **WHEN** a `POST /notify` request is received with a permission-related notification for an existing session
- **THEN** the session's `current_state` SHALL be updated to `waiting_for_permission`
- **AND** a `StateChanged` broadcast event SHALL be emitted

#### Scenario: Other notification sets waiting_for_user
- **WHEN** a `POST /notify` request is received with a non-stop, non-permission notification for an existing session
- **THEN** the session's `current_state` SHALL be updated to `waiting_for_user`
- **AND** a `StateChanged` broadcast event SHALL be emitted

### Requirement: State exposed in status endpoint
The `GET /status` endpoint SHALL include the `current_state` field for each session in the response.

#### Scenario: Status response includes current_state
- **WHEN** a `GET /status` request is received
- **THEN** each session object in the `claudes` array SHALL include a `current_state` field (which MAY be `null` for sessions with unknown state)
- **AND** each session object SHALL include a `pinned` boolean field

### Requirement: State update endpoint
The system SHALL accept `POST /state-update` requests to explicitly set a session's current state.

#### Scenario: Explicit state update
- **WHEN** a `POST /state-update` request is received with `session_id` and `state`
- **THEN** the session's `current_state` SHALL be updated to the provided state value
- **AND** the system SHALL respond with `200 OK`
- **AND** a `StateChanged` broadcast event SHALL be emitted

#### Scenario: State update for unknown session
- **WHEN** a `POST /state-update` request is received for a session that does not exist
- **THEN** the system SHALL respond with `404 Not Found`

### Requirement: State transitions from UserPromptSubmit hook
The system SHALL transition a session's state to `active` when a UserPromptSubmit event is received for that session, completing the idle->active cycle.

#### Scenario: UserPromptSubmit sets session to active
- **WHEN** a `POST /state-update` request is received with `session_id` and `state: "active"` triggered by the UserPromptSubmit hook
- **THEN** the session's `current_state` SHALL be updated to `active`
- **AND** a `StateChanged` broadcast event SHALL be emitted

#### Scenario: UserPromptSubmit for already-active session is idempotent
- **WHEN** a `POST /state-update` request sets `state: "active"` for a session that is already `active`
- **THEN** the session's `current_state` SHALL remain `active` and the system SHALL respond with `200 OK`
