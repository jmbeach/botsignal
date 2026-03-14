## 1. Data Model Updates

- [ ] 1.1 Add `last_updated: Option<DateTime<Utc>>` field to `Session` struct in `models.rs`
- [ ] 1.2 Add `chrono` dependency with `serde` feature if not already present
- [ ] 1.3 Ensure `last_updated` is serialized in API responses (Session serialization)

## 2. Transcript State Inference

- [ ] 2.1 Add `infer_session_state` function in `process_discovery.rs` that reads last entries of a JSONL transcript file and returns a state string
- [ ] 2.2 Implement efficient reverse-read of transcript file (read last N bytes, find complete JSON lines)
- [ ] 2.3 Implement state detection logic: idle (assistant + end_turn), active (user msg or streaming assistant), waiting_for_permission (pending tool use), waiting_for_user (AskUserQuestion)
- [ ] 2.4 Handle edge cases: empty file, unreadable file, malformed JSON lines — all default to `active`

## 3. Startup Discovery Integration

- [ ] 3.1 Call `infer_session_state` during `discover_sessions()` to set `current_state` on discovered sessions instead of `None`
- [ ] 3.2 Read transcript file `mtime` and set `last_updated` on discovered sessions
- [ ] 3.3 Set `last_updated` on tmux-scanned sessions using their transcript file mtime

## 4. Hook Event Updates

- [ ] 4.1 Update `/session-add` route handler to set `last_updated` to `Utc::now()` when adding a session
- [ ] 4.2 Update `/notify` route handler to set `last_updated` to `Utc::now()` on state change
- [ ] 4.3 Update `/state-update` route handler to set `last_updated` to `Utc::now()` on state change

## 5. API & WebSocket Updates

- [ ] 5.1 Verify `last_updated` appears in `GET /status` response (should be automatic via Serialize)
- [ ] 5.2 Verify `last_updated` is included in WebSocket broadcast events

## 6. Tests

- [ ] 6.1 Add unit tests for `infer_session_state` covering: idle, active, waiting_for_user, waiting_for_permission, empty file, malformed lines
- [ ] 6.2 Add test for reverse-read with a large simulated transcript
- [ ] 6.3 Add integration test verifying discovered sessions have non-null state and last_updated
