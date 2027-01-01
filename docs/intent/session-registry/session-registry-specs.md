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

- [x] **REG-005**: When a `POST /session-add` request is received with a body containing `session_id`, the system shall store the session under that id, unless a newer session has overtaken it (REG-042), and respond `200 OK` with an empty body.
- [x] **REG-006**: When a `POST /session-add` request is received for a `session_id` that already exists, the system shall replace the stored record with a newly built one that keeps nothing from the old record except what REG-028 and SESS-049 name, unless a newer session has overtaken the request (REG-042), and respond `200 OK`.
- [x] **REG-007**: When registering a session via `POST /session-add`, the system shall set `permission_mode` from the request body when present, and otherwise from a pane reading of the session's tmux pane when it has one and the reading reports a permission mode (PANE-020), leaving it null otherwise.
- [x] **REG-008**: When registering a session via `POST /session-add` with a `cwd`, the system shall set `branch` to the git branch resolved from that directory, or leave it absent when the directory is not in a git repository.
- [x] **REG-009**: When registering a session via `POST /session-add` with a `tmux_pane`, the system shall set `tmux_session_name` and `tmux_window_name` from that pane's tmux context, leaving both absent when the pane cannot be resolved.
- [x] **REG-010**: When registering a session via `POST /session-add`, the system shall store the request's `terminal_app` verbatim, including the literal `"tmux"` sentinel that marks the session as focus-routed through tmux rather than through a terminal application.
- [x] **REG-011**: When registering a session via `POST /session-add`, the system shall set `last_updated` to the current UTC time in RFC3339 format, and `pinned` to `false` unless the session keeps its own pin (REG-028) or takes over another's (REG-043, REG-044).
- [x] **REG-012**: When a session is registered via `POST /session-add`, the system shall broadcast a `SessionAdded` event carrying the stored session.
- [x] **REG-032**: When registering a session via `POST /session-add`, the system shall set the session's `pid` to the request's `pid` without checking that such a process exists, and to null when the request omits it, including when the record being replaced had one.
- [x] **REG-033**: When registering a session via `POST /session-add`, the system shall clear any stale-candidate record held for that `session_id`, in the same critical section that stores the session.
- [x] **REG-035**: If a `POST /session-add` request carries a non-null `pid` that is not a whole number from 0 to 4294967295, then the system shall respond `422 Unprocessable Entity` and leave the registry unchanged.
- [x] **REG-036**: When the system has started handling a `POST /session-add` request, it shall finish registering the session, saving the record of a session it has made a pane's owner (SESS-028) unless a newer session has overtaken it (REG-042), even if the client disconnects before the response is sent.
- [x] **REG-028**: When `POST /session-add` stores a session under a `session_id` that has a record at that moment, the system shall keep that record's `last_state_change_message_uuid` and `prev_state_change_message_uuid`, null values included, and shall set `pinned` to `true` if that record's `pinned` is `true`, whatever the request's `source`, `tmux_pane`, `pid` and `transcript_path`.

## Replacing an ended session on the same pane

- [x] **REG-037**: When `POST /session-add` stores a session with a tmux pane, the system shall, in the same critical section and whether or not the new session owns the pane, remove every other session that has the same `tmux_pane` and meets either condition: (a) its `pid` is non-null and names no running process, by the check pane ownership uses (SESS-028); or (b) its `pid` is non-null and equals the new session's `pid`, the new session's `source` is `resume` or `clear`, and it was not registered by a request that arrived after the new session's.
- [x] **REG-038**: When `POST /session-add` stores a session with a tmux pane, the system shall keep every other session that has the same `tmux_pane` and meets neither condition of REG-037, including one whose `pid` is null and one that shares the new session's `pid` when the new session's `source` is absent or is anything other than `resume` or `clear`.
- [x] **REG-039**: When `POST /session-add` removes an ended session (REG-037), the system shall clear any stale-candidate record and all session-state bookkeeping (SESS-032) held for the removed session.
- [x] **REG-040**: When `POST /session-add` removes an ended session (REG-037), the system shall broadcast that session's `SessionRemoved` event (STREAM-029) before the new session's `SessionAdded` event, both within the critical section that removes the one and stores the other.
- [x] **REG-041**: When `POST /session-add` removes an ended session (REG-037), the system shall emit an `info`-level log naming the removed session, the new session, and the tmux pane.
- [x] **REG-042**: If, when `POST /session-add` is about to store a session with a tmux pane and a non-null `pid`, a different registered session has the same `tmux_pane` and `pid`, and that session's `POST /session-add` request arrived later with a `source` of `resume` or `clear`, then the system shall respond `200 OK` without storing the session, changing any record already stored under its `session_id`, or broadcasting any event.

## Keeping a pin across session ids

- [x] **REG-043**: When `POST /session-add` removes a pinned session that meets condition (b) of REG-037, the system shall set the new session's `pinned` to `true`.
- [x] **REG-044**: When `POST /session-add` stores a session whose `source` is `resume` or `clear` and whose `tmux_pane` and `pid` match a held pin (REG-045), the system shall set the session's `pinned` to `true` and discard that held pin.
- [x] **REG-045**: When `POST /session-remove` deletes a pinned session that has a tmux pane and a non-null `pid`, the system shall hold a pin for that pane and `pid`.
- [x] **REG-046**: When `POST /session-add` stores a session that has a non-null `pid` and owns its tmux pane (SESS-028), the system shall discard every pin held for that pane with a different `pid`.
- [x] **REG-047**: The system shall not expose held pins (REG-045) in any HTTP response, the event stream included.
- [x] **REG-048**: When a `POST /session-add` request carries a `source`, the system shall accept any string, and shall not include it in any HTTP response, the event stream included.

## Deregistration — `POST /session-remove`

- [x] **REG-013**: When a `POST /session-remove` request is received for a known session, the system shall delete that session from the registry, broadcast a `SessionRemoved` event, and respond `200 OK`.
- [x] **REG-014**: When a `POST /session-remove` request is received for a `session_id` that is not in the registry, the system shall respond `200 OK`, broadcast nothing, and report no removal to notifications.
- [x] **REG-034**: When a `POST /session-remove` request is received, the system shall clear any stale-candidate record held for that `session_id`.
- [x] **REG-015**: The system shall also allow sessions to leave the registry without a `POST /session-remove` request, via the reaper's liveness sweep (`REAP-*`), which deletes the record and broadcasts `SessionRemoved` through the same path.
- [x] **REG-049**: When the system deletes any session record, including for `POST /session-remove` (REG-013), a reaper sweep (REG-015), or `POST /session-add` replacing an ended session (REG-037), it shall report the removal to notifications (NOTIF-035) with the time the record was deleted, from within the critical section that deletes it.

## Reading — `GET /status`

- [x] **REG-016**: When a `GET /status` request is received, the system shall respond `200 OK` with a JSON body `{"claudes": [...]}` containing every tracked session serialized per `REG-001`–`REG-004`.
- [x] **REG-017**: When a `GET /status` request is received and no sessions are tracked, the system shall respond `200 OK` with `{"claudes": []}`.
- [x] **REG-018**: When a `GET /status` request is received, the system shall populate each session's `last_lines` with that session's message preview (`TRANS-001`), whether the session's `current_state` came from a hook, a pane reading, or the transcript.
- [x] **REG-019**: If a session in a `GET /status` response has no `transcript_path` or its transcript preview read gives a missing-file result (`TRANS-005`, `TRANS-019`), then the system shall omit that session's `last_lines` key.
- [x] **REG-020**: When a `GET /status` request is received, each session object shall include a `last_updated` field, which MAY be `null`.

## Pinning — `POST /pin`

- [x] **REG-021**: When a `POST /pin` request is received for a known session, the system shall set that session's `pinned` field to the requested value, leave its `last_updated` as it was, and respond `200 OK` (announced per STREAM-008 and STREAM-030).
- [x] **REG-022**: If a `POST /pin` request names a `session_id` that is not in the registry, then the system shall respond `404 Not Found` and mutate nothing.
- [x] **REG-023**: When a `POST /pin` request sets `pinned` to the value the session already holds, the system shall leave the field at that value and respond `200 OK`.

## `last_updated`

- [x] **REG-024**: When a hook-driven request (`POST /session-add`, `POST /notify`, or `POST /state-update`) mutates a session, the system shall set that session's `last_updated` to the current UTC time in RFC3339 format, including when the request resolves to the session's existing state (`SESS-010`).
- [x] **REG-025**: When the state poller or startup discovery writes a session's `last_updated` (the poller does not write it for a permission-mode change alone, SESS-031), the system shall set it to that session's transcript file modification time, except for a state change the poller takes from a pane reading, for which it shall set the current time.
- [x] **REG-026**: If a session is discovered at startup and its transcript modification time cannot be read, then the system shall leave that session's `last_updated` unset.
- [x] **REG-027**: When a `POST /pin` request mutates a session, the system shall leave that session's `last_updated` unchanged.

## Navigation: `POST /navigate`

- [x] **REG-029**: When a `POST /navigate` request names a known session that has a tmux pane, the system shall invoke the platform's navigate-to-pane operation with that pane and the session's effective terminal application (the session's own `terminal_app` unless absent or the `"tmux"` sentinel, in which case the daemon's configured default) and, when that operation succeeds, respond `200 OK`.
- [x] **REG-030**: If a `POST /navigate` request names a session that does not exist, then the system shall respond `404` without invoking the platform.
- [x] **REG-031**: If a `POST /navigate` request names a session that has no tmux pane, then the system shall respond `422` without invoking the platform.
- [x] **REG-050**: If the navigate-to-pane operation that a `POST /navigate` request invokes returns an error of a kind other than `Unsupported`, then the system shall respond `500` with the JSON body `{"error": "<reason>"}`, where `<reason>` is that error's text, and log the error at warn level.
- [x] **REG-051**: If the navigate-to-pane operation that a `POST /navigate` request invokes returns an error of kind `Unsupported`, then the system shall respond `501` with the JSON body `{"error": "<reason>"}`, where `<reason>` is that error's text, and log the error at warn level.
