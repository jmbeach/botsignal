## MODIFIED Requirements

### Requirement: Session records state-change message anchor [SESS-001]
Each session SHALL carry two optional anchor fields used to delimit the most recent activity window:

- `last_state_change_message_uuid` (string or null) — the uuid of the most recent uuid-bearing transcript JSONL entry observed at the moment the session's `current_state` last changed. Internal bookkeeping; becomes the next `prev_state_change_message_uuid` on the next real transition.
- `prev_state_change_message_uuid` (string or null) — the value `last_state_change_message_uuid` held *before* the most recent state transition. This is the anchor that delimits the window the `messages-since-state-change` endpoint reads from.

Both fields SHALL be updated by every code path that mutates `current_state`, including the `/notify` handler, the `/state-update` handler, and the state poller's inference loop. On every real state transition the daemon SHALL perform `prev = current; current = read_last_message_uuid(transcript)` atomically with the `current_state` write, so the anchors and the new state are always consistent. Idempotent calls (same state) SHALL NOT advance either anchor.

When the current transcript has no uuid-bearing entries at the time of a state change, `last_state_change_message_uuid` SHALL be set to `null`. Both fields SHALL be included in all session serialization (e.g. `GET /status`).

#### Scenario: Notify handler shifts both anchors on state change
- **WHEN** a `POST /notify` request causes a session's `current_state` to change
- **THEN** the session's `prev_state_change_message_uuid` SHALL be set to the value `last_state_change_message_uuid` held immediately before the transition
- **AND** `last_state_change_message_uuid` SHALL be set to the uuid of the last uuid-bearing entry in the session's transcript JSONL at that moment, or `null` if the transcript has none

#### Scenario: State-update handler shifts both anchors on state change
- **WHEN** a `POST /state-update` request causes a session's `current_state` to change
- **THEN** the session's `prev_state_change_message_uuid` SHALL be set to the value `last_state_change_message_uuid` held immediately before the transition
- **AND** `last_state_change_message_uuid` SHALL be set to the uuid of the last uuid-bearing transcript entry, or `null` if the transcript has none

#### Scenario: State poller shifts both anchors when inferred state changes
- **WHEN** the state poller's inference loop detects that a session's inferred `current_state` differs from its stored value
- **THEN** the session's `prev_state_change_message_uuid` SHALL be set to the value `last_state_change_message_uuid` held immediately before the transition
- **AND** `last_state_change_message_uuid` SHALL be set to the uuid of the last uuid-bearing transcript entry at that moment

#### Scenario: Idempotent same-state call does not advance anchors
- **WHEN** a `POST /notify` or `POST /state-update` request resolves to the same `current_state` the session already holds
- **THEN** neither `prev_state_change_message_uuid` nor `last_state_change_message_uuid` SHALL change

#### Scenario: Anchors initialized on session discovery
- **WHEN** a session is discovered at daemon startup and its state is inferred from the transcript
- **THEN** the session's `last_state_change_message_uuid` SHALL be set to the uuid of the last uuid-bearing transcript entry, or `null` if the transcript has none
- **AND** `prev_state_change_message_uuid` SHALL be set to `null` (no prior transition has been observed)

#### Scenario: Anchors included in status response
- **WHEN** a `GET /status` request is received
- **THEN** each session object in the `claudes` array SHALL include both `last_state_change_message_uuid` and `prev_state_change_message_uuid` fields (each MAY be `null`)
