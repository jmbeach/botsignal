---
parent: high-level-design
prefix: SESS
---

# Session State — EARS Specs

## State model & registration

- [x] **SESS-002**: The system shall track a `current_state` for each session; valid values are `active`, `idle`, `waiting_for_user`, and `waiting_for_permission`, and the field MAY be null for sessions inserted without inference.
- [x] **SESS-003**: When a session is registered via `POST /session-add`, the system shall set `current_state` by transcript inference when a transcript path is supplied, and to `active` when none is.

## Hook-driven transitions

- [x] **SESS-005**: When `POST /notify` carries `notification_type` `"stop"` for a known session, the system shall set that session's `current_state` to `idle`.
- [x] **SESS-006**: When `POST /notify` carries `notification_type` `"permission_prompt"` for a known session, the system shall set that session's `current_state` to `waiting_for_permission`.
- [x] **SESS-007**: When `POST /notify` carries any other or no `notification_type` for a known session, the system shall set that session's `current_state` to `waiting_for_user`.
- [x] **SESS-008**: When `POST /state-update` carries a valid state for a known session, the system shall set that session's `current_state` to it; for an unknown session the system shall respond `404`.
- [x] **SESS-009**: If `POST /state-update` carries a state outside the valid set, then the system shall respond `400` and mutate nothing.
- [x] **SESS-010**: When a `/notify` or `/state-update` request resolves to the session's current state (idempotent call), the system shall refresh the session's `last_updated` and shall not advance the state-change anchors.

## Transcript inference (used at discovery, registration, and by the state poller)

- [x] **SESS-011**: When a session is discovered at daemon startup, the system shall set its `current_state` by transcript inference.
- [x] **SESS-012**: During transcript state inference, when the last meaningful entry is an assistant message with `stop_reason` `end_turn` or `stop_sequence`, the system shall infer `idle`.
- [x] **SESS-004**: During transcript state inference, when the last meaningful entry is a user message whose content is exactly `[Request interrupted by user]` (string form or array content block), the system shall infer `idle`.
- [x] **SESS-013**: During transcript state inference, when the last meaningful entry is any other user message, the system shall infer `active`.
- [x] **SESS-014**: During transcript state inference, when the last meaningful entry is an assistant message with `stop_reason` `tool_use`, the system shall infer `waiting_for_user` when its content contains an `AskUserQuestion` tool use and `waiting_for_permission` otherwise.
- [x] **SESS-015**: During transcript state inference, the system shall skip (continue scanning past) assistant entries without a `stop_reason` (still streaming) and entries of non-message types.
- [x] **SESS-016**: During transcript state inference, the system shall skip user entries marked `isMeta` and user entries whose string content contains local-command markup (`<command-name>`, `<local-command-stdout>`, or `<local-command-caveat>`).
- [x] **SESS-017**: If the transcript is empty, missing, unreadable, or contains only malformed lines, then transcript state inference shall return `active`.

## State poller

- [x] **SESS-018**: The state poller shall re-infer each transcript-bearing session's state from its transcript every 5 seconds and apply the inferred state when it differs from the stored state.
- [x] **SESS-019**: While a session's transcript modification time is not newer than its `last_updated`, the state poller shall skip re-inference for that session.

## State-change anchors

- [x] **SESS-001**: Each session shall carry the anchor pair `prev_state_change_message_uuid` and `last_state_change_message_uuid`; on every real `current_state` transition — via `/notify`, `/state-update`, or the state poller — the system shall shift `prev ← last` and set `last` to the uuid of the newest uuid-bearing transcript entry at that moment (null when none exists), initialize `last` from the transcript and `prev` to null at registration or discovery, and always include both fields in `GET /status`.

## Staleness detection (deferred)

- [D] **SESS-020**: When the state poller evaluates a session whose `current_state` is `active` and whose transcript modification time is older than the configured staleness threshold, the system shall set that session's `current_state` to `idle`.
- [D] **SESS-021**: The staleness check shall apply only to sessions whose `current_state` is `active`; sessions in any other state shall not be changed by it.
- [D] **SESS-022**: The staleness threshold shall be configurable as `stale_session_timeout_secs` in `settings.toml`, defaulting to 300 seconds, with 0 disabling staleness detection.
