---
parent: high-level-design
prefix: REG
---

# Session Registry — EARS Specs

## Session record & serialization

- [x] **REG-001**: The system shall represent each tracked session as a record keyed by `session_id`, carrying `transcript_path`, `cwd`, `pid`, `permission_mode`, `tmux_pane`, `terminal_app`, `current_state`, `last_updated`, `last_state_change_message_uuid`, `prev_state_change_message_uuid`, `branch`, `tmux_session_name`, `tmux_window_name`, `last_lines`, and `pinned`, using those names verbatim on the wire.
- [x] **REG-002**: When serializing a session, the system shall always emit `transcript_path`, `cwd`, `pid`, `permission_mode`, `tmux_pane`, `terminal_app`, `current_state`, `last_updated`, `last_state_change_message_uuid`, and `prev_state_change_message_uuid`, using `null` when the value is absent.
- [x] **REG-003**: When serializing a session, the system shall omit the `last_lines`, `branch`, `tmux_session_name`, and `tmux_window_name` keys entirely when their values are absent.
- [x] **REG-004**: The system shall always emit a session's `pinned` boolean, defaulting it to `false` for any session record that does not specify it.

## Registration — `POST /session-add`

- [x] **REG-005**: When a `POST /session-add` request is received with a body containing `session_id`, the system shall store the session under that id and respond `200 OK` with an empty body.
- [x] **REG-006**: When a `POST /session-add` request is received for a `session_id` that already exists, the system shall replace the stored record in its entirety with a newly built one and respond `200 OK`.
- [x] **REG-007**: When registering a session via `POST /session-add`, the system shall set `permission_mode` from the request body when present, and otherwise from a pane reading of the session's tmux pane when it has one and the reading reports a permission mode (PANE-020), leaving it null otherwise.
- [x] **REG-008**: When registering a session via `POST /session-add` with a `cwd`, the system shall set `branch` to the git branch resolved from that directory, or leave it absent when the directory is not in a git repository.
- [x] **REG-009**: When registering a session via `POST /session-add` with a `tmux_pane`, the system shall set `tmux_session_name` and `tmux_window_name` from that pane's tmux context, leaving both absent when the pane cannot be resolved.
- [x] **REG-010**: When registering a session via `POST /session-add`, the system shall store the request's `terminal_app` verbatim, including the literal `"tmux"` sentinel that marks the session as focus-routed through tmux rather than through a terminal application.
- [x] **REG-011**: When registering a session via `POST /session-add`, the system shall set `pinned` to `false` and `last_updated` to the current UTC time in RFC3339 format.
- [x] **REG-012**: When a session is registered via `POST /session-add`, the system shall broadcast a `SessionAdded` event carrying the stored session.
- [x] **REG-032**: When registering a session via `POST /session-add`, the system shall set the session's `pid` to the request's `pid` without checking that such a process exists, and to null when the request omits it, including when the record being replaced had one.
- [x] **REG-033**: When registering a session via `POST /session-add`, the system shall clear any stale-candidate record held for that `session_id`, in the same critical section that stores the session.
- [x] **REG-035**: If a `POST /session-add` request carries a non-null `pid` that is not a whole number from 0 to 4294967295, then the system shall respond `422 Unprocessable Entity` and leave the registry unchanged.
- [x] **REG-036**: When the system has started handling a `POST /session-add` request, it shall finish registering the session, saving the record of a session it has made a pane's owner (SESS-028), even if the client disconnects before the response is sent.
- [D] **REG-028**: When a `POST /session-add` request is received for a `session_id` that already exists, the system shall preserve that session's `pinned` flag and both state-change anchors while refreshing the payload-derived fields.

## Deregistration — `POST /session-remove`

- [x] **REG-013**: When a `POST /session-remove` request is received for a known session, the system shall delete that session from the registry, broadcast a `SessionRemoved` event, and respond `200 OK`.
- [x] **REG-014**: When a `POST /session-remove` request is received for a `session_id` that is not in the registry, the system shall respond `200 OK` and broadcast nothing.
- [x] **REG-034**: When a `POST /session-remove` request is received, the system shall clear any stale-candidate record held for that `session_id`.
- [x] **REG-015**: The system shall also allow sessions to leave the registry without a `POST /session-remove` request, via the reaper's liveness sweep (`REAP-*`), which deletes the record and broadcasts `SessionRemoved` through the same path.

## Reading — `GET /status`

- [x] **REG-016**: When a `GET /status` request is received, the system shall respond `200 OK` with a JSON body `{"claudes": [...]}` containing every tracked session serialized per `REG-001`–`REG-004`.
- [x] **REG-017**: When a `GET /status` request is received and no sessions are tracked, the system shall respond `200 OK` with `{"claudes": []}`.
- [x] **REG-018**: When a `GET /status` request is received, the system shall populate each session's `last_lines` with up to the last 5 valid JSON entries from that session's transcript, read per `TRANS-*`, whether the session's `current_state` came from a hook, a pane reading, or the transcript.
- [x] **REG-019**: If a session in a `GET /status` response has no `transcript_path` or its transcript cannot be opened, then the system shall omit that session's `last_lines` key.
- [x] **REG-020**: When a `GET /status` request is received, each session object shall include a `last_updated` field, which MAY be `null`.

## Pinning — `POST /pin`

- [x] **REG-021**: When a `POST /pin` request is received for a known session, the system shall set that session's `pinned` field to the requested value, broadcast a `StateChanged` event carrying the session's current state (`"unknown"` when `current_state` is unset), and respond `200 OK`.
- [x] **REG-022**: If a `POST /pin` request names a `session_id` that is not in the registry, then the system shall respond `404 Not Found` and mutate nothing.
- [x] **REG-023**: When a `POST /pin` request sets `pinned` to the value the session already holds, the system shall leave the field at that value and respond `200 OK`.

## `last_updated`

- [x] **REG-024**: When a hook-driven request (`POST /session-add`, `POST /notify`, or `POST /state-update`) mutates a session, the system shall set that session's `last_updated` to the current UTC time in RFC3339 format, including when the request resolves to the session's existing state (`SESS-010`).
- [x] **REG-025**: When the state poller or startup discovery writes a session's `last_updated` (the poller does not write it for a permission-mode change alone, SESS-031), the system shall set it to that session's transcript file modification time, except for a state change the poller takes from a pane reading, for which it shall set the current time.
- [x] **REG-026**: If a session is discovered at startup and its transcript modification time cannot be read, then the system shall leave that session's `last_updated` unset.
- [x] **REG-027**: When a `POST /pin` request mutates a session, the system shall leave that session's `last_updated` unchanged.

## Navigation: `POST /navigate`

- [x] **REG-029**: When a `POST /navigate` request names a known session that has a tmux pane, the system shall invoke the platform's navigate-to-pane operation with that pane and the session's effective terminal application (the session's own `terminal_app` unless absent or the `"tmux"` sentinel, in which case the daemon's configured default) and respond `200 OK`, including when the platform operation fails (the failure is logged at warn level).
- [x] **REG-030**: If a `POST /navigate` request names a session that does not exist, then the system shall respond `404` without invoking the platform.
- [x] **REG-031**: If a `POST /navigate` request names a session that has no tmux pane, then the system shall respond `422` without invoking the platform.
