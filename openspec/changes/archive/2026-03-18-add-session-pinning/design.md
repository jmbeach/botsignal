## Context

Claudewatch tracks Claude Code sessions via a daemon that exposes a REST API and WebSocket endpoint. Sessions are stored in a `HashMap<String, Session>` in shared state. The `Session` struct currently tracks metadata like `session_id`, `current_state`, `transcript_path`, etc. There is no concept of user-level session preferences like pinning.

## Goals / Non-Goals

**Goals:**
- Allow users to mark sessions as pinned via the API
- Expose pin state in `GET /status` and WebSocket broadcasts
- Keep the implementation minimal — pinning is a simple boolean flag

**Non-Goals:**
- Persisting pin state across daemon restarts (sessions are already ephemeral)
- Pin ordering or priority logic (left to UI consumers)
- Bulk pin/unpin operations

## Decisions

### Decision 1: Single `/pin` endpoint with `pinned` boolean in body vs. separate `/pin` and `/unpin` endpoints

**Choice**: Single `POST /pin` endpoint with a `pinned: bool` field in the request body.

**Rationale**: A single endpoint is simpler to maintain, mirrors the existing `POST /state-update` pattern, and avoids route proliferation. The request body is `{ session_id, pinned }`.

**Alternative considered**: Separate `/pin` and `/unpin` endpoints — rejected because it doubles the route surface for a simple toggle.

### Decision 2: Add `pinned` field directly to `Session` struct

**Choice**: Add `pinned: bool` with `#[serde(default)]` to `Session`.

**Rationale**: Pinning is a per-session attribute. Adding it to the existing struct keeps things simple and ensures it's automatically included in status responses and WebSocket broadcasts. Default `false` means no migration needed.

### Decision 3: Broadcast on pin change

**Choice**: Emit a `StateChanged` event when pin status changes, reusing the existing broadcast mechanism.

**Rationale**: WebSocket clients already listen for `StateChanged` events. Emitting on pin change keeps clients in sync without adding a new event type. The client can check the `pinned` field on the session to detect pin changes.

## Risks / Trade-offs

- **[Risk] No new event type for pin changes** → Clients must inspect the session object to distinguish pin changes from state changes. Mitigation: This is acceptable for now since the client always receives the full session state. A dedicated event type can be added later if needed.
- **[Risk] Pin state lost on daemon restart** → This is consistent with how all session data works today (sessions are re-discovered from processes). Mitigation: Acceptable trade-off; pin state is non-critical UI metadata.
