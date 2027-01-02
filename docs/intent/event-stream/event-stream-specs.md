---
parent: high-level-design
prefix: STREAM
---

# Event Stream — EARS Specs

## Event bus

- [x] **STREAM-001**: The system shall hold a `tokio::sync::broadcast` sender of `StateEvent` with capacity 100 in the application state, and sending on it shall succeed even when no client is connected.
- [x] **STREAM-002**: The `StateEvent` enum shall provide exactly the variants `SessionAdded { session }`, `SessionUpdated { session }`, and `SessionRemoved { session_id }`.

## Announcing changes

- [x] **STREAM-003**: When `POST /session-add` stores a session, the system shall broadcast `SessionAdded` carrying that session, whether or not its session id was already registered.
- [x] **STREAM-004**: When `POST /session-remove` removes a session that was registered, the system shall broadcast `SessionRemoved` carrying its session id; for a session id that was not registered it shall broadcast nothing.
- [x] **STREAM-005**: When the reaper removes a session, the system shall broadcast `SessionRemoved` carrying that session's id.
- [x] **STREAM-029**: When `POST /session-add` removes an ended session that a new session replaces on its tmux pane (REG-037), the system shall broadcast `SessionRemoved` carrying the removed session's id.
- [x] **STREAM-006**: When `POST /state-update` changes a session's `current_state` to a different value, the system shall broadcast one `SessionUpdated` carrying the updated session.
- [x] **STREAM-007**: When `POST /notify` changes a session's `current_state` to a different value, the system shall broadcast one `SessionUpdated` carrying the updated session.
- [x] **STREAM-008**: When `POST /pin` changes a session's `pinned` flag to a different value, the system shall broadcast one `SessionUpdated` carrying the updated session.
- [x] **STREAM-009**: When a state poller cycle changes a session's state, its permission mode, its git branch, or any combination of them, the system shall broadcast one `SessionUpdated` for that session in that cycle, carrying the updated session.
- [x] **STREAM-030**: When a `POST /state-update`, `POST /notify` or `POST /pin` request leaves both the session's `current_state` and its `pinned` flag as they were, the system shall broadcast nothing, even if the request refreshed the session's `last_updated`.
- [x] **STREAM-031**: The system shall broadcast each `StateEvent` while holding the state lock under which it made the change the event announces.

## `GET /events`

- [x] **STREAM-032**: When a `GET /events` request passes the Bearer middleware (AUTH-013), the system shall respond `200 OK` with `Content-Type: text/event-stream` and keep the response open.
- [x] **STREAM-033**: The system shall serve `GET /events` on every address the daemon is bound to, loopback or not.
- [x] **STREAM-034**: The system shall not accept the API key for `GET /events` in the URL or in a cookie: a request that carries the key only there shall be refused as one with no `Authorization` header (AUTH-014).
- [x] **STREAM-035**: The system shall send each event on a `GET /events` response as one `event:` line naming it and one `data:` line holding its JSON payload, with no `id:` line.
- [x] **STREAM-036**: When a `GET /events` request carries a `Last-Event-ID` header, the system shall ignore the header.
- [x] **STREAM-037**: While a `GET /events` response has carried nothing for 15 seconds, the system shall send a Server-Sent Events comment line on it.

## Snapshot

- [x] **STREAM-015**: When a `GET /events` response starts, the system shall send as its first event a `snapshot` with the payload `{"claudes":[…]}` holding every registered session.
- [x] **STREAM-017**: When building any `snapshot` event, the system shall copy the registered sessions and subscribe to the event bus within one acquisition of the state lock, so that every change is either in the snapshot or in the events after it, and never in both.

## Events after the snapshot

- [x] **STREAM-018**: When a `SessionAdded` reaches a connected `GET /events` client, the system shall send a `session_added` event with the payload `{"session":{…}}`.
- [x] **STREAM-021**: When a `SessionUpdated` reaches a connected `GET /events` client, the system shall send a `session_updated` event with the payload `{"session":{…}}`.
- [x] **STREAM-019**: When a `SessionRemoved` reaches a connected `GET /events` client, the system shall send a `session_removed` event with the payload `{"session_id":"…"}`.
- [x] **STREAM-016**: Each session in a `snapshot`, `session_added` or `session_updated` event shall have the same fields as in a `GET /status` response, with the same rules for null and absent values, `last_lines` included (REG-001 to REG-003, TRANS-005, TRANS-019).
- [x] **STREAM-022**: When the system sends an event that carries sessions, it shall read each session's `last_lines` (TRANS-001) at that time, without holding the state lock and on a thread reserved for blocking work.
- [x] **STREAM-043**: The system shall send events on a `GET /events` response in the order in which they were broadcast, finishing one event's `last_lines` reads before it sends the next event.

## Falling behind

- [x] **STREAM-023**: If the event bus drops an event that a connected `GET /events` client has not collected, then the system shall discard the other events waiting for that client, send it a new `snapshot` (STREAM-017), and keep the response open.
- [x] **STREAM-045**: When the system sends a client a new `snapshot` because the event bus dropped events that client had not collected (STREAM-023), the system shall log at info level how many events the client missed.

## How a stream ends

- [x] **STREAM-025**: When a `GET /events` client closes its connection, the system shall drop that client's subscription to the event bus without waiting for another event.
- [x] **STREAM-038**: When the state's end-of-streams flag is set, the system shall end every open `GET /events` response that has sent its first `snapshot`, without sending anything further on it.
- [x] **STREAM-039**: If the state's end-of-streams flag is set before a `GET /events` response has sent its first `snapshot`, then the system shall send that `snapshot` and end the response.
- [x] **STREAM-040**: When the future given to `event_stream::end_streams_after` completes, `end_streams_after` shall set the state's end-of-streams flag and then complete.

## Browser access

- [x] **STREAM-041**: When a request to the authenticated router carries an `Origin` of `http://localhost` or `http://127.0.0.1` with an explicit port, the system shall name that origin in the response's `Access-Control-Allow-Origin`, on every endpoint and whatever the response status.
- [x] **STREAM-042**: When a request to the authenticated router carries any other `Origin`, including `http://localhost` with no port, the system shall not send `Access-Control-Allow-Origin`.
- [x] **STREAM-044**: When the authenticated router receives a CORS preflight request, the system shall answer it without requiring an `Authorization` header, and shall name in `Access-Control-Allow-Headers` the headers the page asked to send.
