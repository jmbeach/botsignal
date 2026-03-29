## MODIFIED Requirements

### Requirement: Session state tracking
The system SHALL track the current activity state of each Claude Code session. Valid states are `active`, `idle`, `waiting_for_user`, `waiting_for_permission`, and `unknown`. The state SHALL be updated based on hook events received by the daemon. After each state mutation, the system SHALL emit a broadcast event to notify WebSocket subscribers of the change. For sessions discovered at startup, the state SHALL be inferred from the transcript JSONL file rather than defaulting to `null`. Each session SHALL also include a `pinned` boolean field (default `false`) that is exposed in all session serialization. Additionally, the polling loop SHALL validate cached session fields (`cwd`, `branch`) against actual system state each cycle and correct any discrepancies.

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

#### Scenario: Cached CWD validated against running process each poll cycle
- **WHEN** the polling loop runs and a session's cached `cwd` differs from the actual `cwd` of its running process
- **THEN** the session's `cwd` SHALL be updated to the actual value
- **AND** the session's `branch` SHALL be re-derived from the corrected `cwd`
- **AND** a `SessionUpdated` broadcast event SHALL be emitted

#### Scenario: Cached fields unchanged when matching reality
- **WHEN** the polling loop runs and a session's cached fields match actual system state
- **THEN** no reconciliation update SHALL be produced for that session
