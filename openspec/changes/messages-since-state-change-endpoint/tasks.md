## 1. Session model [SESS-001]

- [ ] 1.1 Add `last_state_change_message_uuid: Option<String>` field to `Session` in `src/models.rs`, default `None`, serialized in all session JSON.
- [ ] 1.2 Update session constructors / test fixtures to include the new field.

## 2. Anchor capture [SESS-001]

- [ ] 2.1 Add a helper (e.g. `read_last_message_uuid(transcript_path)`) in `src/process_discovery.rs` that reads the last JSONL line and extracts its `uuid`, returning `Option<String>`.
- [ ] 2.2 In `/notify` handler (`src/routes.rs`) update `last_state_change_message_uuid` whenever `current_state` changes, using the helper above.
- [ ] 2.3 In `/state-update` handler (`src/routes.rs`) update `last_state_change_message_uuid` whenever `current_state` changes.
- [ ] 2.4 In `src/state_poller.rs`, when inferred state differs from stored state, update `last_state_change_message_uuid` before broadcasting.
- [ ] 2.5 On session discovery / startup state inference, initialize `last_state_change_message_uuid` to the last transcript uuid (or `None` if empty).

## 3. Endpoint [MSGS-001]

- [ ] 3.1 Add a `messages_since_state_change` handler in `src/routes.rs` for `GET /sessions/:session_id/messages-since-state-change`.
- [ ] 3.2 Handler: look up session; return `404` if unknown.
- [ ] 3.3 Handler: read the transcript JSONL; if missing/unreadable respond `200 OK` with `anchor_found: false, messages: []`.
- [ ] 3.4 Handler: if `last_state_change_message_uuid` is `None`, respond with all messages and `anchor_found: false`.
- [ ] 3.5 Handler: otherwise scan lines for the anchor uuid; if not found respond `anchor_found: false, messages: []`; if found respond with all subsequent lines and `anchor_found: true`.
- [ ] 3.6 Wire the route into the Axum router.

## 4. Tests

- [ ] 4.1 Unit test for `read_last_message_uuid` over sample transcripts (empty, one line, many lines, malformed).
- [ ] 4.2 Integration test: state change via `/notify` updates `last_state_change_message_uuid` on the session.
- [ ] 4.3 Integration test: state change via `/state-update` updates the anchor.
- [ ] 4.4 Integration test: `GET /sessions/:id/messages-since-state-change` returns post-anchor lines.
- [ ] 4.5 Integration test: anchor missing from transcript yields `anchor_found: false` and empty messages.
- [ ] 4.6 Integration test: unknown session yields `404`.

## 5. Documentation

- [ ] 5.1 Document the new endpoint and the `last_state_change_message_uuid` field in `README.md` (or relevant docs under `docs/`).
