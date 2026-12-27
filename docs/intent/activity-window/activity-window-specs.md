---
parent: high-level-design
prefix: MSGS
---

# Activity Window — EARS Specs

## Endpoint contract

- [x] **MSGS-001**: When `GET /sessions/:session_id/messages-since-state-change` is received for a known session, the system shall respond `200 OK` with a JSON object `{session_id, anchor_uuid, anchor_found, messages}` in which `anchor_uuid` is the session's `prev_state_change_message_uuid` and `messages` holds the raw transcript JSONL entries following the entry whose `uuid` equals that anchor, in file order, with `anchor_found: true`; if the session has no transcript path or the file cannot be opened, then, whether or not `prev_state_change_message_uuid` is null, it shall respond `200 OK` with `anchor_uuid` set to that value, `anchor_found: false`, and an empty `messages`; otherwise, if `prev_state_change_message_uuid` is null, then it shall respond `200 OK` with `anchor_uuid: null`, `anchor_found: false`, and `messages` containing every entry in the transcript; if the anchor is recorded but no transcript entry carries that uuid, then it shall respond `200 OK` with `anchor_found: false` and an empty `messages`; and for an unknown `session_id` it shall respond `404 Not Found`.

## Unreadable transcripts and lines

- [x] **MSGS-004**: If any read of the session's transcript fails after the file was opened for `GET /sessions/:session_id/messages-since-state-change`, then the system shall attempt no further read for that request and shall respond `200 OK` with `anchor_uuid` set to the session's `prev_state_change_message_uuid`, `anchor_found: false`, and an empty `messages`, whether or not that anchor is null or was among the entries read before the failure.
- [x] **MSGS-005**: If the session's transcript cannot be opened for `GET /sessions/:session_id/messages-since-state-change` for any reason other than that it does not exist, or a read of it fails as described in `MSGS-004`, then the system shall report the failure as `TRANS-022` requires.
- [x] **MSGS-006**: When a transcript line read for `GET /sessions/:session_id/messages-since-state-change` is not valid UTF-8 or not valid JSON, the system shall leave that line out and continue with the next one.
- [x] **MSGS-007**: If the session's transcript is cut shorter while it is being read for `GET /sessions/:session_id/messages-since-state-change`, then the system shall treat the point where the file now ends as the end of the transcript, not as a failed read (`MSGS-004`).

## Window extent

- [x] **MSGS-002**: When `GET /sessions/:session_id/messages-since-state-change` resolves its anchor, the system shall return every transcript entry after that anchor through the end of the transcript as of the request, with no upper cutoff — including the entry that triggered the most recent state transition and any entries appended after it.

## Payload fidelity

- [x] **MSGS-003**: When `GET /sessions/:session_id/messages-since-state-change` returns messages, the system shall include every entry in the window unfiltered — entries without a `uuid`, `system` entries, and entries marked `isSidechain` — as raw JSON values in file order, leaving all type and role filtering to the client.
