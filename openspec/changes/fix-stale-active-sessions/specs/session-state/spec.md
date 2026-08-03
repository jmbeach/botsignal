## MODIFIED Requirements

### Requirement: Session state tracking
The system SHALL track the current activity state of each Claude Code session. Valid states are `active`, `idle`, `waiting_for_user`, `waiting_for_permission`, and `unknown`. The state SHALL be updated based on hook events received by the daemon. After each state mutation, the system SHALL emit a broadcast event to notify WebSocket subscribers of the change. For sessions discovered at startup, the state SHALL be inferred from the transcript JSONL file rather than defaulting to `null`. Each session SHALL also include a `pinned` boolean field (default `false`) that is exposed in all session serialization. When inferring state from a transcript, user messages with content exactly equal to `[Request interrupted by user]` (in either string or array content block format) SHALL be treated as indicating an `idle` session. Additionally, the state poller SHALL periodically check whether `active` sessions have become stale based on the transcript file's modification time and the configured staleness threshold, transitioning them to `idle` when the threshold is exceeded.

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

#### Scenario: Interrupted session is inferred as idle
- **WHEN** the state inference function reads the transcript for a session
- **AND** the last meaningful entry is a user message with content exactly equal to `[Request interrupted by user]` (whether stored as a plain string or as an array content block with `type: "text"`)
- **THEN** the session's `current_state` SHALL be inferred as `idle`

#### Scenario: Stale active session is transitioned to idle
- **WHEN** the state poller evaluates a session with `current_state` of `active`
- **AND** the transcript file's modification time exceeds the configured staleness threshold
- **THEN** the session's `current_state` SHALL be updated to `idle`
- **AND** a `StateChanged` broadcast event SHALL be emitted
