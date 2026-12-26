---
parent: high-level-design
prefix: WS
---

# WebSocket Streaming — EARS Specs

## Event bus

- [x] **WS-001**: The system shall hold a `tokio::sync::broadcast` sender of `StateEvent` with capacity 100 in the application state, and sending on it shall succeed even when no subscriber is connected.
- [x] **WS-002**: The `StateEvent` enum shall provide exactly the variants `SessionAdded { session }`, `SessionRemoved { session_id }`, `StateChanged { session_id, state }`, and `SessionUpdated { session }`.

## Event emission

- [x] **WS-003**: When `POST /session-add` inserts a session, the system shall broadcast `SessionAdded` carrying that session.
- [x] **WS-004**: When `POST /session-remove` removes a session that was present, the system shall broadcast `SessionRemoved` carrying its session id; for a session id that was not present it shall broadcast nothing.
- [x] **WS-005**: When the reaper removes a session it has judged dead, the system shall broadcast `SessionRemoved` carrying that session id.
- [x] **WS-029**: When `POST /session-add` removes an ended session that a new session replaces on its tmux pane (REG-037), the system shall broadcast `SessionRemoved` carrying the removed session's id, within the critical section that removes it.
- [x] **WS-006**: When `POST /state-update` writes a session's `current_state`, the system shall broadcast `StateChanged` carrying the session id and the newly written state.
- [x] **WS-007**: When `POST /notify` writes a session's `current_state` as its state effect, the system shall broadcast `StateChanged` carrying the session id and the newly written state.
- [x] **WS-008**: When `POST /pin` sets a session's `pinned` flag, the system shall broadcast `StateChanged` carrying the session id and the session's unchanged `current_state`, using the literal `"unknown"` when `current_state` is null.
- [x] **WS-009**: When a state poller cycle applies a new state, a new permission mode, or both to a session, the system shall broadcast one `SessionUpdated` for that session in that cycle, carrying the full updated session.

## `GET /ws` admission

- [x] **WS-010**: When a client requests `GET /ws` and the daemon is bound to a loopback address (IPv4 `127.0.0.0/8` or IPv6 `::1`), the system shall permit the request to proceed to token validation.
- [ ] **WS-028**: The bind address `ws_handler` evaluates for the loopback gate shall be the address the daemon actually listens on.
- [ ] **WS-011**: If a client requests `GET /ws` while the daemon is bound to a non-loopback address, then the system shall respond `403 Forbidden` with a JSON body stating that the WebSocket endpoint is only available on loopback addresses, shall not upgrade the connection, and shall not evaluate the token.
- [x] **WS-012**: If a request to `GET /ws` carries no `token` query parameter, or a `token` that does not equal the daemon's API key, then the system shall respond `401 Unauthorized` with a JSON error body and shall not upgrade the connection.
- [x] **WS-013**: When a request to `GET /ws` passes the loopback and token gates, the system shall upgrade the connection to WebSocket.
- [x] **WS-014**: The `GET /ws` endpoint shall be exempt from the Bearer-token middleware that guards the REST routes and shall authenticate solely by its `token` query parameter.

## Initial snapshot

- [x] **WS-015**: When a `/ws` connection is upgraded, the system shall send as its first frame a JSON text message `{"event":"snapshot","data":{"claudes":[…]}}` containing every session currently registered.
- [x] **WS-016**: Each session in a `/ws` `snapshot` frame shall carry a `last_lines` field holding that session's message preview (`TRANS-001`), and shall omit the `last_lines` key (REG-003) when the session has no `transcript_path` or its transcript preview read gives a missing-file result (`TRANS-005`, `TRANS-019`).
- [x] **WS-017**: When building a `/ws` snapshot, the system shall subscribe to the broadcast channel within the same state-lock acquisition that reads the session map, so that no mutation falls between the snapshot's contents and the first streamed event.

## Streamed event frames

- [x] **WS-018**: When a `SessionAdded` event reaches a connected `/ws` client, the system shall send `{"event":"session_added","data":{"session":{…}}}` with the session's `last_lines` populated at send time.
- [x] **WS-019**: When a `SessionRemoved` event reaches a connected `/ws` client, the system shall send `{"event":"session_removed","data":{"session_id":"…"}}` carrying only the session id.
- [x] **WS-020**: When a `StateChanged` event reaches a connected `/ws` client, the system shall send `{"event":"state_changed","data":{"session_id":"…","state":"…"}}`.
- [ ] **WS-021**: When a `SessionUpdated` event reaches a connected `/ws` client, the system shall send `{"event":"session_updated","data":{"session":{…}}}` with the session's `last_lines` populated at send time.
- [x] **WS-022**: The system shall populate `last_lines` per frame at serialization time rather than storing it on the session, and shall omit it from `state_changed` and `session_removed` frames.

## Lag recovery and lifecycle

- [ ] **WS-023**: If a connected `/ws` client falls further behind than the broadcast channel's capacity, then the system shall send that client a fresh `snapshot` frame reflecting current state instead of the events it missed, and shall keep the connection open.
- [x] **WS-024**: While a `/ws` connection is open, the system shall ignore any text or binary message the client sends, never reading from the socket.
- [x] **WS-025**: When a send to a `/ws` client fails, the system shall end that connection's forwarding loop and release its broadcast subscription.
- [x] **WS-026**: When the broadcast channel is closed, the system shall end every `/ws` connection's forwarding loop.
- [D] **WS-027**: While a `/ws` connection is idle, the system shall answer WebSocket ping frames with pong frames.
