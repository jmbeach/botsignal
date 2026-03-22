## MODIFIED Requirements

### Requirement: Session state tracking
The system SHALL track the current activity state of each Claude Code session. Valid states are `active`, `idle`, `waiting_for_user`, `waiting_for_permission`, and `unknown`. The state SHALL be updated based on hook events received by the daemon. After each state mutation, the system SHALL emit a broadcast event to notify WebSocket subscribers of the change. For sessions discovered at startup, the state SHALL be inferred from the transcript JSONL file rather than defaulting to `null`. Each session SHALL also include a `pinned` boolean field (default `false`) that is exposed in all session serialization.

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

#### Scenario: Status response includes current_state
- **WHEN** a `GET /status` request is received
- **THEN** each session object in the `claudes` array SHALL include a `current_state` field (which MAY be `null` for sessions with unknown state)
- **AND** each session object SHALL include a `pinned` boolean field
