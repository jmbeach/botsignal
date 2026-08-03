## 1. Configuration

- [ ] 1.1 Add `stale_session_timeout_secs` field to `Settings` struct in `src/settings.rs` with `#[serde(default = "default_stale_timeout")]` defaulting to 300
- [ ] 1.2 Update `Default` impl for `Settings` to include the new field

## 2. State Poller Changes

- [ ] 2.1 Update `spawn_state_poller` to accept and pass the staleness threshold to `poll_state_shared`
- [ ] 2.2 Add a staleness pass in `check_transcripts()`: after the existing mtime-based inference loop, iterate sessions where `current_state == Some("active")` and the transcript mtime is older than the threshold — produce a `StateUpdate` to `idle` for those sessions
- [ ] 2.3 Load `stale_session_timeout_secs` from settings at daemon startup and pass it through to the state poller

## 3. Integration

- [ ] 3.1 Update `Commands::Start` in `src/main.rs` to read `stale_session_timeout_secs` from settings and pass it to `spawn_state_poller`

## 4. Tests

- [ ] 4.1 Add unit test: active session with old mtime is transitioned to idle when threshold exceeded
- [ ] 4.2 Add unit test: active session with recent mtime is NOT transitioned to idle
- [ ] 4.3 Add unit test: non-active session (idle, waiting_for_user) with old mtime is NOT transitioned
- [ ] 4.4 Add unit test: threshold of 0 disables staleness detection

## 5. Spec Verification

- [ ] 5.1 Update session-state spec in `openspec/specs/session-state/spec.md` with the new stale-active scenario
- [ ] 5.2 Create `openspec/specs/stale-session-detection/spec.md` from the change spec
