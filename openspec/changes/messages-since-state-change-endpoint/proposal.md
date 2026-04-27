## Why

When botsignal fires a state change (e.g. session goes idle or waiting-for-user), clients only receive metadata plus the last 5 transcript lines. Consumers that want the full set of transcript messages produced during the most recent activity window — user prompts, tool calls, tool results, assistant output, whatever — have no way to fetch them. Clients know best which entry types they care about; botsignal should just hand over everything from the *previous* transition onward and let the caller filter.

This is especially useful for websocket consumers: they already receive every status transition in real time, but have no way to fetch the messages that were produced between the prior transition and the current one. This endpoint fills that gap.

### Anchor semantics (lagging anchor)

A first-pass design captured a single anchor *at the moment of the state change* and returned messages strictly after it. Manual testing showed this is the wrong window: the message that *triggered* the transition (e.g., the assistant's final reply that caused state → idle) becomes the anchor and is therefore excluded from the response. Callers see only what is appended *after* the transition (often just a `system away_summary` line), not the activity that led up to it.

This change uses a **lagging anchor** instead: the session tracks two anchors, and the endpoint reads from the *previous* transition's anchor with no upper bound. Concretely, on every real state transition the daemon shifts `current → prev` and recaptures `current` from the latest transcript uuid. The endpoint resolves `prev` and returns everything from there to end-of-file. This naturally includes the message that triggered the most recent transition plus the entire activity window that preceded it.

## What Changes

- Add an HTTP endpoint to fetch all transcript messages (raw JSONL entries of any type) emitted since a session's *previous* state transition. Clients filter on their side.
- Track two per-session state-change anchors:
  - `prev_state_change_message_uuid` — the anchor as of the previous transition; this is what the endpoint reads.
  - `last_state_change_message_uuid` — the anchor as of the most recent transition; internal bookkeeping that becomes the next `prev` on the next transition.
- Populate and maintain both anchors in every code path that mutates `current_state` (the `/notify` handler, the `/state-update` handler, the state poller's inference loop, and session registration). Idempotent calls (same state) advance neither anchor.
- Endpoint reads the session's transcript JSONL, locates the `prev` UUID, and returns every message after it through end-of-file. If the anchor is missing (e.g. transcript rotated), return an empty list with a flag indicating the anchor was not found. If `prev` is `null` (fewer than two transitions have happened), return all transcript entries with `anchor_found: false`.

## Capabilities

### New Capabilities
- `messages-since-state-change` [MSGS-001]: HTTP endpoint that returns transcript messages a session has produced since its previous observed state transition, through the current end of the transcript.

### Modified Capabilities
- `session-state` [SESS-001]: Session now carries two state-change anchors (`prev_state_change_message_uuid` and `last_state_change_message_uuid`) that shift on every real `current_state` transition.

## Impact

- New route handler in `src/routes.rs`.
- `Session` struct in `src/models.rs` carries two anchor fields (both optional UUID strings).
- `src/state_poller.rs` and the `/notify` and `/state-update` flows in `src/routes.rs` shift both anchors on every real state change. Idempotent same-state calls do not advance either.
- `src/process_discovery.rs` (transcript reading) reused to scan the JSONL for the `prev` anchor and collect subsequent messages.
- No breaking changes to existing endpoints; both anchor fields are additive in `GET /status`.
