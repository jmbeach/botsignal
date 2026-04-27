## 1. Session model [SESS-001]

- [ ] 1.1 Keep `last_state_change_message_uuid: Option<String>` on `Session` in `src/models.rs`. Add a second field `prev_state_change_message_uuid: Option<String>`, default `None`, also `#[serde(default)]` so it's always serialized in `GET /status`.
- [ ] 1.2 Update session constructors / fixtures (production code only — tests should be reworked, not patched) to set both fields.

## 2. Anchor capture [SESS-001]

- [ ] 2.1 Reuse `read_last_message_uuid(transcript_path)` in `src/process_discovery.rs` (already exists; no change needed).
- [ ] 2.2 In `/notify` handler (`src/routes.rs`), when `current_state` truly changes, perform `prev = current; current = read_last_message_uuid(...)` atomically with the state write. Idempotent same-state calls advance neither field. Continue doing the disk read outside the session mutex (existing drop-the-lock pattern).
- [ ] 2.3 In `/state-update` handler (`src/routes.rs`), apply the same shift on real state transitions; idempotent calls advance neither.
- [ ] 2.4 In `src/state_poller.rs`, when inferred state differs from stored state, shift both anchors (`prev = current; current = uuid_at_detection_time`) before broadcasting `SessionUpdated`. The captured uuid should still be read in Phase 2 (no lock held); the shift happens in Phase 3 under the mutex.
- [ ] 2.5 On session discovery / startup state inference (and on `POST /session-add`), initialize `last_state_change_message_uuid` to the latest transcript uuid (or `None`) and `prev_state_change_message_uuid` to `None`.

## 3. Endpoint [MSGS-001]

- [ ] 3.1 Update the `messages_since_state_change` handler in `src/routes.rs` to read `prev_state_change_message_uuid` (not `last_state_change_message_uuid`).
- [ ] 3.2 Handler: look up session; return `404` if unknown.
- [ ] 3.3 Handler: read the transcript JSONL; if missing/unreadable respond `200 OK` with `anchor_found: false, messages: []`.
- [ ] 3.4 Handler: if `prev_state_change_message_uuid` is `None`, respond `anchor_uuid: null, anchor_found: false, messages: <all transcript entries>`.
- [ ] 3.5 Handler: otherwise scan lines for the `prev` uuid; if not found respond `anchor_found: false, messages: []`; if found respond `anchor_found: true, messages: <entries after the anchor through end-of-file>` (no upper cutoff at `last_state_change_message_uuid`).
- [ ] 3.6 Update the response field doc to reflect that `anchor_uuid` reports the `prev` boundary.

## 4. Tests

- [ ] 4.1 Existing test `read_last_message_uuid` cases stay valid; no change.
- [ ] 4.2 Update `tests/anchor_notify_tests.rs`: assert that on a real state change, `prev` becomes the uuid that was previously in `last`, and `last` becomes the uuid at the moment of the new transition. Add a coverage case for the very first transition (where `prev` was `None` and stays `None`-or-becomes-prior-init-value depending on init policy — see §2.5).
- [ ] 4.3 Update `tests/anchor_state_update_tests.rs` similarly.
- [ ] 4.4 Update `tests/anchor_state_poller_tests.rs` similarly.
- [ ] 4.5 Update `tests/anchor_discovery_tests.rs`: assert `prev = None` after discovery.
- [ ] 4.6 Update `tests/messages_since_state_change_tests.rs`:
  - Rename "post-anchor" assertions to read from `prev`, not `last`.
  - Add a test: after a single real transition, the assistant message that triggered the transition appears in the response (the regression manual test surfaced).
  - Add a test: after two transitions, the response contains all messages from `prev` through end-of-file, including any entries appended *after* the second transition.
- [ ] 4.7 Update `tests/anchor_notify_tests.rs` (idempotent case): same-state `/notify` advances neither `prev` nor `last`.
- [ ] 4.8 Update `tests/status_anchor_tests.rs` to assert both `prev_state_change_message_uuid` and `last_state_change_message_uuid` are present in the `GET /status` response (each MAY be null).

## 5. Documentation

- [ ] 5.1 Update `README.md`: rename the documented anchor field to call out both fields, explain the lagging-anchor semantics, and clarify the response window (from `prev` to end-of-file, no upper cutoff). Keep the websocket-pairing note.
