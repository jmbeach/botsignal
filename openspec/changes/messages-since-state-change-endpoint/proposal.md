## Why

When botsignal fires a state change (e.g. session goes idle or waiting-for-user), clients only receive metadata plus the last 5 transcript lines. Consumers that want the full set of transcript messages produced during the most recent window — user prompts, tool calls, tool results, assistant output, whatever — have no way to fetch them. Clients know best which entry types they care about; botsignal should just hand over everything since the last state change and let the caller filter.

This is especially useful for websocket consumers: they already receive every status transition in real time, but have no way to fetch the messages that were produced between the prior transition and the current one. This endpoint fills that gap.

## What Changes

- Add an HTTP endpoint to fetch all transcript messages (raw JSONL entries of any type) emitted since a session's most recent state change. Clients filter on their side.
- Track a per-session "state change anchor" — the UUID of the last transcript message observed at the moment state flipped — alongside existing session fields.
- Populate and maintain the anchor in the state inference path (both `/notify` handler and the state poller) whenever a session's `current_state` changes.
- Endpoint reads the session's transcript JSONL, locates the anchor UUID, and returns every message after it. If the anchor is missing (e.g. transcript rotated), return an empty list with a flag indicating the anchor was not found.

## Capabilities

### New Capabilities
- `messages-since-state-change` [MSGS-001]: HTTP endpoint that returns transcript messages a session has produced since its last observed state transition.

### Modified Capabilities
- `session-state` [SESS-001]: Session now carries a state-change anchor (last-message UUID captured when state changed) that must be updated on every state transition.

## Impact

- New route handler in `src/routes.rs`.
- `Session` struct in `src/models.rs` gains an anchor field (optional UUID string).
- `src/state_poller.rs` and the `/notify` flow in `src/routes.rs` update the anchor when `current_state` changes.
- `src/process_discovery.rs` (transcript reading) reused to scan the JSONL for the anchor and collect subsequent messages.
- No breaking changes to existing endpoints; anchor field is additive.
