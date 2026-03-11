## Context

claudewatch tracks Claude Code sessions in memory and exposes them via `GET /status`. Currently, sessions only store static metadata (session_id, cwd, transcript_path, permission_mode, tmux_pane, terminal_app). There is no indication of what a session is currently doing.

Claude Code emits four hook events that claudewatch already handles:
- **SessionStart** → `session-add` CLI → `POST /session-add`
- **SessionEnd** → `session-remove` CLI → `POST /session-remove`
- **Notification** → `notify` CLI → `POST /notify` (fires for permission prompts, idle timeouts, etc.)
- **Stop** → `notify` CLI → `POST /notify` (fires when Claude finishes generating)

These events naturally map to session states and can be used to infer what each session is doing.

## Goals / Non-Goals

**Goals:**
- Add a `current_state` field to the `Session` model that reflects the session's last-known activity state
- Expose `current_state` in the `/status` endpoint response
- Derive state transitions from existing hook events without requiring new hooks
- Keep the state model simple and extensible

**Non-Goals:**
- Real-time state streaming (WebSocket, SSE) — polling `/status` is sufficient
- Historical state tracking or state transition logs
- New hook configuration — leverage existing hook setup
- UI/dashboard — this change only adds the data; consumers are out of scope

## Decisions

### Decision 1: State enum values

Use a string enum with the following states:
- `active` — Session is actively working (set on SessionStart, and after Stop events indicate work is happening)
- `idle` — Claude has finished generating and is waiting (set on Stop hook)
- `waiting_for_user` — Claude needs user input (set on Notification with appropriate type)
- `waiting_for_permission` — Claude needs permission approval (set on Notification with permission type)
- `unknown` — Default/initial state when no hook data is available (e.g., discovered sessions)

**Rationale**: These states map directly to observable hook events. Using strings (not a Rust enum in the API) keeps the JSON response forward-compatible—new states can be added without breaking consumers. Internally, a Rust enum with Serialize/Deserialize handles this cleanly.

**Alternatives considered**: A boolean `is_active` field was considered but provides too little information. A numeric status code was considered but is less readable and harder to extend.

### Decision 2: State update mechanism

Reuse existing endpoints rather than adding new ones:
- `POST /session-add` sets initial state to `active`
- `POST /notify` updates session state based on `notification_type`:
  - `notification_type: "stop"` → sets state to `idle`
  - `notification_type` containing permission-related info → sets state to `waiting_for_permission`
  - Other notifications → sets state to `waiting_for_user`
- Add a new `POST /state-update` endpoint for explicit state changes if hooks carry state info directly

**Rationale**: The existing hooks already carry enough context to infer state. Adding state-update logic to `/notify` and `/session-add` avoids new CLI subcommands and hook configuration. The `/state-update` endpoint provides a clean extension point.

**Alternatives considered**: A dedicated `/session-state` endpoint was considered but would require a new CLI subcommand and hook configuration change. Using the existing notify path is simpler.

### Decision 3: State field is optional with default

The `current_state` field on `Session` will be `Option<String>` with `#[serde(default)]`, defaulting to `None` which serializes as `null`. Sessions discovered via process scanning or tmux scanning at startup will have `current_state: None` (unknown). Hook-registered sessions start as `"active"`.

**Rationale**: Keeps backward compatibility — existing consumers that don't know about `current_state` can ignore it. Process-discovered sessions have no hook context to infer state from.

**Alternatives considered**: Making it a required field with `"unknown"` default was considered, but `Option` is more idiomatic Rust and clearly distinguishes "we don't know" from "we know it's in some state."

## Risks / Trade-offs

- **[Stale state]** → If a hook event is missed (daemon restart, network error), state may not reflect reality. **Mitigation**: The reaper already handles stale sessions. State is best-effort and consumers should treat it as "last known" rather than guaranteed current.

- **[Notification type parsing]** → The `notification_type` field values from Claude Code are not formally documented and may change. **Mitigation**: Default unknown notification types to `waiting_for_user` as a safe fallback. Log unrecognized types for observability.

- **[Non-breaking but additive API change]** → Adding a new field to the JSON response could surprise consumers doing strict schema validation. **Mitigation**: The field is optional/nullable. Document the change.
