## Why

Sessions discovered at daemon startup currently have `null` (unknown) state because no hook events have been received yet. By parsing the transcript JSONL file, we can infer whether a session is idle, active, or waiting — giving the UI accurate state from the moment the daemon starts. Additionally, sessions lack a `last_updated` timestamp, making it impossible to know when state last changed.

## What Changes

- Parse the last entries of a session's transcript JSONL file at startup to determine initial state:
  - `idle` — last entry is a completed assistant message with `stop_reason: "end_turn"`
  - `active` — recent user message or assistant message still streaming/executing tools
  - `waiting_for_user` / `waiting_for_permission` — last entry is a `PreToolUse` hook result or `AskUserQuestion` tool use
- Add a `last_updated` timestamp field to the session data model
  - Default to the transcript file's filesystem modified time at discovery
  - Update on each hook event (notify, state-update, etc.)
- Expose `last_updated` in the `/status` endpoint and WebSocket broadcast events

## Capabilities

### New Capabilities
- `startup-state-detection`: Detect session state from transcript JSONL content at daemon startup instead of defaulting to unknown

### Modified Capabilities
- `session-management`: Add `last_updated` timestamp field to the session data model, populated from transcript mtime at discovery and updated on hook events
- `session-state`: Discovered sessions use transcript-inferred state instead of `null`
- `transcript-parsing`: Add parsing logic to detect session activity state from transcript entries

## Impact

- `src/` — Session struct gains `last_updated` field; startup discovery logic enhanced with transcript state inference
- `/status` API — Response includes `last_updated` per session
- WebSocket events — Broadcast events include `last_updated`
- Transcript parsing module — New functions to infer state from JSONL entries
