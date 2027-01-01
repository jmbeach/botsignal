---
parent: high-level-design
prefix: STREAM
---

# Event Stream

## Context and Current State

This segment owns the daemon's live updates: the in-process event bus that every change to a session is announced on, and `GET /events`, which sends those announcements to a client as Server-Sent Events. A client connects once, receives every session, and from then on receives only what changed. Without it, a dashboard would have to poll `GET /status` and compare the answers.

The bus is a `tokio::sync::broadcast::Sender<StateEvent>` held in `State` alongside the session map (`src/models.rs`). `State::broadcast` never blocks or fails, whether or not a client is connected. The bus is created with capacity 100, so at least the last 100 events wait for each subscriber to collect them; a client further behind than the bus holds is sent the sessions afresh (*Falling behind*).

The endpoint is in `src/event_stream.rs`. It is one of the routes behind the Bearer middleware and is available on whatever address the daemon is bound to.

## The event bus

`StateEvent` (`src/models.rs`) has three variants.

| Variant | Payload | Announced when |
|---|---|---|
| `SessionAdded` | the session | `POST /session-add` stores a session, whether or not its id was already registered |
| `SessionUpdated` | the session | a registered session changes in any other way: its state, permission mode, git branch or pin |
| `SessionRemoved` | the session's id | a registered session is removed, by `POST /session-remove`, by a new session replacing it on its pane, or by the reaper |

**One shape for every change.** `SessionUpdated` carries the whole session whatever changed and whoever noticed. A state change reported by a hook, a state change read from the pane, a new permission mode, a new git branch and a pin toggle all look the same to a client, which replaces its copy.

**Only changes are announced.** A request that leaves a session's state and pin as they were announces nothing: a hook repeating the state the session is already in, or a pin set to the value it already has. `last_updated` moving on its own is not a change. A repeated hook still refreshes it on the record, so the value a client holds can be older than the one `GET /status` returns, until the session's next announcement.

**A registration is always announced**, as `SessionAdded`, even when the session was already registered. Clients therefore treat `session_added` for an id they know as a replacement.

**Announced under the lock.** Every event is sent while holding the state lock that made the change, and each client is sent them in that order, so events arrive in the order the changes were made. The session in an event is a copy taken at that moment.

## `GET /events`

A request with a valid Bearer key is answered `200 OK` with `Content-Type: text/event-stream`, and the response stays open. A missing or wrong key gets the middleware's `401`, before any stream starts. No other rule applies to this endpoint.

Browser clients must read the stream with `fetch` and `response.body`. `EventSource` cannot send the `Authorization` header, and the key is not accepted in the URL or in a cookie. See [`decisions/live-updates-over-server-sent-events.md`](decisions/live-updates-over-server-sent-events.md).

From a terminal:

```
curl -N -H "Authorization: Bearer $BOTSIGNAL_API_KEY" http://127.0.0.1:3456/events
```

### Events on the wire

Each event has an `event:` line with its name and one `data:` line of JSON.

```
event: session_removed
data: {"session_id":"abc"}
```

| `event:` | `data:` | Client's response |
|---|---|---|
| `snapshot` | `{"claudes": [<session>, …]}`, every registered session | replace everything it holds |
| `session_added` | `{"session": <session>}` | add the session, or replace the one with that id |
| `session_updated` | `{"session": <session>}` | replace the session with that id |
| `session_removed` | `{"session_id": "…"}` | drop the session |

`<session>` is the session record as `GET /status` returns it, including `last_lines`. `snapshot` has the same body as a `GET /status` response.

A client ignores event names it does not know, so that events can be added. Events carry no `id:`, and the endpoint ignores a `Last-Event-ID` header: a client that reconnects is sent a snapshot, never the events it missed.

A comment line (`:`) is sent after 15 seconds without an event. Clients skip it, as the format requires. It keeps idle connections open and lets the daemon notice a client that vanished without closing its connection.

### The snapshot

The first event is always a `snapshot`. The daemon copies the sessions and subscribes to the bus while holding the state lock once, so every change is either in the snapshot or among the events after it, never in neither and never in both.

`last_lines` is read from the transcript when an event is sent, for each session in it, after the lock is released. The read can be slow, so it runs on a thread kept for blocking work and does not hold up other requests. The key is absent when the session has no transcript path or the read reports a missing file.

### Falling behind

A client that reads too slowly falls behind the bus. Once the bus is full, each new announcement drops the oldest event, whether or not that client has collected it. When a client has missed an event this way, the daemon discards the rest of its backlog too, subscribes afresh, and sends a new `snapshot`, taking both under one lock as for the first. Keeping the backlog would send events older than the snapshot they follow. The connection stays open. The daemon logs how many events were missed at info level, so a client that keeps falling behind, and each time causes a transcript read for every session, can be seen.

### How a stream ends

- **The client disconnects.** The daemon sees the connection close and drops the subscription.
- **The daemon is told to stop.** A flag in `State` marks that streams are to end. Every open stream watches it and ends at once, without sending what is left of its backlog, and a stream that has not yet sent its first snapshot sends that and then ends. The client sees an ordinary end of response.

A client that sees the stream end, for whatever reason, reconnects and starts again from the snapshot. How long it waits is its own choice; the daemon sends no `retry:`.

An open stream is an unfinished request, and a graceful shutdown waits for those. So the flag must be set when the stop signal arrives, before the drain begins. `event_stream::end_streams_after(state, stop)` does this. It waits for the future it is given, sets the flag, and returns. The daemon wraps its stop signal in it (`daemon` § Shutdown), which is all the daemon does for this segment.

Setting the flag cannot release a client that keeps its connection open but has stopped reading, such as a suspended `curl`. Once the connection's buffers are full, the daemon is waiting to write and does not get as far as ending the stream. The daemon's limit on the drain covers that client (`daemon` § Shutdown).

## Browser access

Pages served over plain HTTP from `localhost` or `127.0.0.1` may call any endpoint, as long as their address names a port. Browsers leave out port 80, so a page served there is refused. Preflight checks are answered before the Bearer check, since browsers send no key with them. The daemon's answer to a browser's preflight check names the headers the page asked to send. It does not answer with the wildcard `*`, because under the Fetch standard the wildcard does not cover `Authorization`, and a page that cannot send that header cannot read the stream.

## Segment boundaries

- **auth** owns the Bearer middleware in front of `/events`. This segment adds no check of its own.
- **session-registry** and **session-state** own what changes a session and when. This segment owns which of those changes are announced, and what a client receives.
- **reaper** owns which dead sessions are removed.
- **transcripts** owns the preview read behind `last_lines`. This segment owns which events carry it.
- **daemon** owns the stop signals and the drain. This segment owns ending its streams once told to.

## Relies on

- `/events` is admitted by the Bearer middleware and by nothing else (`auth` § Bearer middleware, AUTH-012). Pinned in `tests/stream_auth_tests.rs`.
- Events carry the registry's session record under its rules for absent values (`session-registry` § The `Session` record, REG-001 to REG-003). Pinned in `tests/stream_last_lines_tests.rs`, which compares a snapshot with `GET /status`.
- `last_lines` is the transcript preview read, and is left out when that read reports a missing file (`transcripts` § The transcript readers, TRANS-001, TRANS-005, TRANS-019). Pinned in `tests/stream_last_lines_tests.rs`.
- The sessions removed during a registration are the ones the registry replaces (`session-registry` § Replacing the session a pane held before, REG-037, REG-040). Pinned by `clients_hear_of_the_removal_then_the_new_session` in `tests/session_replacement_tests.rs`.
- The daemon ends streams through `end_streams_after` when a stop signal arrives (`daemon` § Shutdown, DAEMON-018, DAEMON-022). Pinned by `open_event_stream_does_not_delay_exit` in `tests/daemon_shutdown_tests.rs`.

## Decisions & Alternatives

| Decision | Chosen | Alternatives Considered | Rationale |
|----------|--------|------------------------|-----------|
| Transport and admission | Server-Sent Events behind the Bearer check, read with `fetch` | WebSocket with the key in the URL; WebSocket with the key as first message; polling `/status` | See [`decisions/live-updates-over-server-sent-events.md`](decisions/live-updates-over-server-sent-events.md). |
| Bind addresses | Available on any | Refuse non-loopback binds | The key travels as it does for every other endpoint, so the stream exposes nothing `GET /status` does not. A rule here alone would protect nothing. |
| Announcing a change | `SessionUpdated` with the whole session, for every kind of change | A small state-only event for hooks and the whole session for the poller; one event per kind of change | A client needs one rule, replace the session, and cannot end up with a new state beside an old preview or pin. The cost is one transcript preview read per event and client. |
| Pin toggles | Announced as `SessionUpdated` | A `session_pinned` event | The session already carries `pinned`. No known client reacts to a pin differently from any other change. |
| Requests that change nothing | Announce nothing | Announce whenever `last_updated` moves; also stop refreshing `last_updated` | Hooks repeat the same state on nearly every tool call, so announcing them would show clients activity that did not happen. `last_updated` keeps its meaning on the record, at the price of clients holding an older value between changes. |
| Event delivery | In-process `tokio::sync::broadcast`, capacity 100 | A queue per client; an unbounded channel | One sender and many independent readers is what the broadcast channel is. Its fixed size means a stalled client cannot use up memory. |
| Falling behind | Subscribe afresh and send a snapshot | Disconnect; replay with `id:` and `Last-Event-ID`; snapshot but keep the backlog | The sessions are small and always at hand, so sending them again is simpler than keeping a history. Keeping the backlog would follow the current state with older ones. |
| Where the event's name goes | The `event:` field, with the payload alone in `data:` | An `{"event", "data"}` object inside `data:` | The format has a field for it, which stream readers and `curl` output already show. |
| Ending streams at shutdown | A flag in `State` that streams watch, set by a wrapper around the daemon's stop signal | Each stream listens for signals itself; close the event bus | Which signals stop the daemon stays the daemon's decision. A flag also ends a stream that opens after it was set, which a one-time message would miss. |
| Browser preflight answer | Name the headers the page asked for | `*`; a fixed list | `*` does not cover `Authorization`. A fixed list would refuse pages that send any other header, for no gain: only local pages get this far. |

## Open Questions & Future Decisions

1. **Should streams share one transcript read per event?** Each connected client causes its own preview read. This is cheap for the one or two dashboards in use.

## Behavioral Quirks

- **A removal is a removal.** `session_removed` looks the same whether the session ended, was replaced on its pane, or was reaped.
- **`last_updated` on the stream can trail `GET /status`.** Repeated hooks refresh it without an announcement.
- **The preview is as fresh as the last event.** A transcript growing without a state change announces nothing, so `last_lines` stays as it was sent.
- **Browsers allow six HTTP/1.1 connections per site.** Each open dashboard tab holds one for its stream, so with six tabs open, requests from any of them wait.

## References

- `event-stream-specs.md`: this segment's EARS specs (`STREAM-*`).
- [`decisions/live-updates-over-server-sent-events.md`](decisions/live-updates-over-server-sent-events.md): the transport decision.
- `docs/high-level-design.md`: the local-only tenet, and rebuild-don't-persist, which the snapshot follows.
- `src/event_stream.rs` (the endpoint and `end_streams_after`), `src/models.rs` (`StateEvent`, `State::broadcast`), `src/lib.rs` (route and browser access).
