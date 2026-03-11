## 1. Model Changes

- [ ] 1.1 Add `SessionState` enum to `models.rs` with variants: `Active`, `Idle`, `WaitingForUser`, `WaitingForPermission`, `Unknown` (with serde rename to lowercase snake_case strings)
- [ ] 1.2 Add `current_state: Option<SessionState>` field to `Session` struct with `#[serde(default)]`
- [ ] 1.3 Add `state: Option<String>` field to `SessionAddRequest` (optional, defaults to `active` in handler)
- [ ] 1.4 Create `StateUpdateRequest` struct with `session_id: String` and `state: SessionState`

## 2. Route Handlers

- [ ] 2.1 Update `session_add` handler to set `current_state` to `Some(SessionState::Active)` for new sessions
- [ ] 2.2 Update `notify` handler to update session state based on `notification_type`: `"stop"` → `Idle`, permission-related → `WaitingForPermission`, other → `WaitingForUser`
- [ ] 2.3 Add `state_update` handler for `POST /state-update` that sets session state explicitly (404 if session not found)
- [ ] 2.4 Register `/state-update` route in `lib.rs` router

## 3. Process Discovery & Startup

- [ ] 3.1 Update `scan_tmux_panes` in `tmux.rs` to set `current_state: None` for discovered sessions
- [ ] 3.2 Update `discover_sessions` in `process_discovery.rs` to set `current_state: None` for discovered sessions

## 4. Tests

- [ ] 4.1 Add test: session-add sets current_state to active
- [ ] 4.2 Add test: stop notification sets state to idle
- [ ] 4.3 Add test: non-stop notification sets state to waiting_for_user
- [ ] 4.4 Add test: state-update endpoint updates state and returns 200
- [ ] 4.5 Add test: state-update for unknown session returns 404
- [ ] 4.6 Add test: status response includes current_state field

## 5. Documentation

- [ ] 5.1 Update `docs/Endpoints.md` with new `current_state` field in status response and new `/state-update` endpoint
