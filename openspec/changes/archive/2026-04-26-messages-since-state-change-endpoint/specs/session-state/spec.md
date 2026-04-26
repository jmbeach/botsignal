## ADDED Requirements

### Requirement: Session records state-change message anchor [SESS-001]
Each session SHALL carry an optional `last_state_change_message_uuid` field (string or null) that records the uuid of the most recent transcript JSONL message observed at the moment the session's `current_state` last changed. The field SHALL be updated by every code path that mutates `current_state`, including the `/notify` handler, the `/state-update` handler, and the state poller's inference loop. When the current transcript has no messages at the time of a state change, the field SHALL be set to `null`. The field SHALL be included in all session serialization (e.g. `GET /status`).

#### Scenario: Notify handler updates anchor on state change
- **WHEN** a `POST /notify` request causes a session's `current_state` to change
- **THEN** the session's `last_state_change_message_uuid` SHALL be set to the uuid of the last entry in the session's transcript JSONL at that moment, or `null` if the transcript has no entries

#### Scenario: State-update handler updates anchor on state change
- **WHEN** a `POST /state-update` request causes a session's `current_state` to change
- **THEN** the session's `last_state_change_message_uuid` SHALL be set to the uuid of the last entry in the session's transcript JSONL at that moment, or `null` if the transcript has no entries

#### Scenario: State poller updates anchor when inferred state changes
- **WHEN** the state poller's inference loop detects that a session's inferred `current_state` differs from its stored value
- **THEN** the session's `last_state_change_message_uuid` SHALL be set to the uuid of the last entry in the session's transcript JSONL at that moment

#### Scenario: Anchor initialized on session discovery
- **WHEN** a session is discovered at daemon startup and its state is inferred from the transcript
- **THEN** the session's `last_state_change_message_uuid` SHALL be set to the uuid of the last entry in the transcript, or `null` if the transcript has no entries

#### Scenario: Anchor included in status response
- **WHEN** a `GET /status` request is received
- **THEN** each session object in the `claudes` array SHALL include a `last_state_change_message_uuid` field (which MAY be `null`)
