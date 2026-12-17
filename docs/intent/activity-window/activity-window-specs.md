---
parent: high-level-design
prefix: MSGS
---

# Activity Window — EARS Specs

## Endpoint contract

- [x] **MSGS-001**: When `GET /sessions/:session_id/messages-since-state-change` is received for a known session, the system shall respond `200 OK` with a JSON object `{session_id, anchor_uuid, anchor_found, messages}` in which `anchor_uuid` is the session's `prev_state_change_message_uuid` and `messages` holds the raw transcript JSONL entries following the entry whose `uuid` equals that anchor, in file order, with `anchor_found: true`; if the session's transcript path is absent or the file cannot be read, then it shall respond `200 OK` with `anchor_found: false` and an empty `messages`; if `prev_state_change_message_uuid` is null, then it shall respond `200 OK` with `anchor_uuid: null`, `anchor_found: false`, and `messages` containing every entry in the transcript; if the anchor is recorded but no transcript entry carries that uuid, then it shall respond `200 OK` with `anchor_found: false` and an empty `messages`; and for an unknown `session_id` it shall respond `404 Not Found`.

## Window extent

- [x] **MSGS-002**: When `GET /sessions/:session_id/messages-since-state-change` resolves its anchor, the system shall return every transcript entry from that anchor through the end of the transcript as of the request, with no upper cutoff — including the entry that triggered the most recent state transition and any entries appended after it.

## Payload fidelity

- [x] **MSGS-003**: When `GET /sessions/:session_id/messages-since-state-change` returns messages, the system shall include every entry in the window unfiltered — entries without a `uuid`, `system` entries, and entries marked `isSidechain` — as raw JSON values in file order, leaving all type and role filtering to the client.
