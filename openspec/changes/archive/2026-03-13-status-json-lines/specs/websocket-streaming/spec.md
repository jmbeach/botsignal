## MODIFIED Requirements

### Requirement: Initial state snapshot
The system SHALL send a full state snapshot to each client immediately after a WebSocket connection is established, including the last 5 transcript lines for each session.

#### Scenario: Client receives snapshot on connect
- **WHEN** a WebSocket connection is established
- **THEN** the server SHALL send a JSON message with `{"event": "snapshot", "data": {"claudes": [...]}}` containing all current sessions
- **AND** each session in the snapshot SHALL include a `last_lines` field with up to 5 parsed JSON values from its transcript file, or `null` if unavailable

### Requirement: Real-time state event streaming
The system SHALL push state change events to all connected WebSocket clients whenever internal state is mutated. Session added events SHALL include `last_lines`.

#### Scenario: Session added event
- **WHEN** a session is added via `POST /session-add`
- **THEN** all connected WebSocket clients SHALL receive a JSON message with `{"event": "session_added", "data": {"session": {...}}}` containing the new session data including `last_lines`

#### Scenario: Session removed event
- **WHEN** a session is removed via `POST /session-remove`
- **THEN** all connected WebSocket clients SHALL receive a JSON message with `{"event": "session_removed", "data": {"session_id": "..."}}`

#### Scenario: State changed event
- **WHEN** a session's state is updated (via `POST /state-update`, `POST /notify`, or the reaper)
- **THEN** all connected WebSocket clients SHALL receive a JSON message with `{"event": "state_changed", "data": {"session_id": "...", "state": "..."}}`
