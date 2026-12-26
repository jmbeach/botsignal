---
parent: high-level-design
prefix: WS
---

# WebSocket Streaming

## Context and Current State

This segment owns the daemon's real-time push channel: the in-process event bus that every state mutation writes to, and the `GET /ws` endpoint that turns a subscription to that bus into a JSON stream a browser or CLI client can follow. Without it, a dashboard watching a fleet of sessions would have to poll `GET /status` on a timer and diff the result; with it, a client connects once, receives the whole world, and then receives only what changed.

The bus is a `tokio::sync::broadcast::Sender<StateEvent>` held in `State` alongside the session map (`src/models.rs`). It is created with capacity 100 — that number is the lag threshold that determines when a slow client is dropped forward onto a fresh snapshot rather than fed the events it missed. `State::broadcast` is fire-and-forget: it discards the "no receivers" error, so mutations are never blocked or failed by the absence of WebSocket clients.

The endpoint lives in `src/routes.rs::ws_handler` and is wired in `src/lib.rs::build_authenticated_router_with_bind_addr`. It is mounted on the router *outside* the merged, auth-middleware-wrapped route set, and reads the API key and the daemon's bind address from router-wide `Extension` layers. Upgrade negotiation is handled by axum's `WebSocketUpgrade`.

## The event bus

`StateEvent` (`src/models.rs`) has four variants. It derives `Clone` and `Debug` but deliberately not `Serialize`; the wire JSON is written by hand in `ws_handler`.

| Variant | Payload | Produced by |
|---|---|---|
| `SessionAdded` | `session: Session` | `POST /session-add` |
| `SessionRemoved` | `session_id: String` | `POST /session-remove` (only when a session was actually removed), `POST /session-add` for each ended session it replaces on the pane, the reaper |
| `StateChanged` | `session_id: String`, `state: String` | `POST /notify`, `POST /state-update`, `POST /pin` |
| `SessionUpdated` | `session: Session` | the state poller, on a new state or a new permission mode |

Emission guarantees, stated as the mutating paths see them:

- **Session added.** `session_add` inserts the session and immediately broadcasts `SessionAdded` carrying a clone of the inserted session. `last_lines` is `None` at this point; the WebSocket layer fills it in per-subscriber.
- **Session removed.** `session_remove` broadcasts `SessionRemoved` only if the map actually contained the id — an unknown id still answers `200` but emits nothing. `session_add` broadcasts the same variant for each ended session the new one replaces on its pane, before the new session's `SessionAdded`, and the reaper broadcasts it when a sweep removes a dead session, so subscribers cannot tell these removals apart.
- **State updated.** `/state-update` and `/notify`'s state effect both broadcast `StateChanged` with the session id and the newly written state string. Both do so inside the compare-and-retry block that guards the anchor rotation, so the event is emitted under the same lock acquisition that wrote the state.
- **Pin toggled.** `/pin` broadcasts `StateChanged` carrying the session's *unchanged* current state (or the literal `"unknown"` when `current_state` is `None`) purely to nudge subscribers to re-read. No state actually changed.
- **Poller transition.** The state poller's apply phase broadcasts `SessionUpdated` with the full session after writing a new state or a new permission mode (WS-009). The same conceptual change therefore reaches subscribers in two different shapes depending on which producer won.

## The `/ws` endpoint

The handler applies three gates before any upgrade happens, in this order:

1. **Loopback gate.** If the daemon's bind address is not a loopback address, respond `403 Forbidden` with a JSON body `{"error": "WebSocket endpoint is only available on loopback addresses"}`. `IpAddr::is_loopback` accepts both `127.0.0.0/8` and `::1`, so an IPv6 loopback bind is allowed. This gate runs before token validation, so a non-loopback daemon answers `403` even for a wrong token — the bind decision is not a secret worth protecting behind auth. The address the gate reads arrives as a router-wide `Extension`, injected when the router is built; the running daemon currently injects a constant rather than its real listen address, which defeats the gate (see Technical Debt).
2. **Token gate.** The `token` query parameter must equal the API key exactly; a missing parameter is treated as the empty string. A mismatch is `401 Unauthorized` with `{"error": "invalid or missing token"}`.
3. **Upgrade.** `WebSocketUpgrade::from_request` runs last; a request that passes both gates but is not a valid upgrade request gets axum's own rejection response.

Once upgraded, the socket is a one-way stream. The handler owns the socket for the life of the connection and never reads from it.

### Snapshot and event frames

Every frame is a JSON text message of the form `{"event": "<name>", "data": {...}}`.

| Frame | Shape |
|---|---|
| `snapshot` | `{"claudes": [ <session>, … ]}` — every session currently in the map, each with `last_lines` populated |
| `session_added` | `{"session": <session>}` — full session, `last_lines` populated |
| `session_removed` | `{"session_id": "…"}` — bare id, no session object |
| `state_changed` | `{"session_id": "…", "state": "…"}` |
| `session_updated` | `{"session": <session>}` — full session, `last_lines` populated |

The snapshot is sent immediately after upgrade, before any live event. It is built by cloning the session map under the lock, subscribing to the broadcast channel *while still holding the lock*, then dropping the lock and reading each session's transcript tail. Subscribing under the lock is what makes the stream gapless: no mutation can slip between the snapshot's contents and the first event the subscriber receives.

`last_lines` is the transcripts segment's preview of the session's recent messages (`transcripts` § The transcript readers), and the key is omitted when the session has no transcript path or that read reports a missing file. It always comes from the transcript, including for a session whose state comes from its tmux pane. It is never stored in the session map — it is populated per-frame, immediately before serialization, on the `snapshot`, `session_added`, and `session_updated` paths only. `state_changed` and `session_removed` carry no transcript content at all.

The `session_updated` wire shape is untested end-to-end: no test has observed a poller-driven event over a real socket, and the shape above is read off `ws_handler` rather than off a passing assertion.

### Lag recovery and lifecycle

The forwarding loop reacts to three outcomes of `rx.recv()`:

- **`Ok(event)`** — serialize per the table above and send. A send failure breaks the loop; that is the only way the server learns the client is gone.
- **`Err(Lagged(n))`** — the subscriber fell more than 100 events behind. Rather than replaying, the handler re-reads the whole session map and sends a fresh `snapshot`, so the client resynchronizes on current truth and the skipped events are intentionally never delivered.
- **`Err(Closed)`** — the daemon's sender is gone; exit the loop.

Because the handler never awaits a read on the socket, client-sent text and binary frames are ignored by construction, and a close frame or TCP drop is noticed only when the next send fails. Client pings go unanswered for the same reason: the WebSocket library queues a pong only while the socket is being read (`WS-027`, deferred).

## Segment boundaries

- **auth** owns the Bearer middleware that protects every REST route. `/ws` sits deliberately outside it and performs its own query-parameter token check; that check and the loopback gate are this segment's.
- **session-registry** and **session-state** own *when* a mutation happens and what it writes; this segment owns that each mutation emits an event and what a subscriber receives as a result.
- **reaper** owns liveness sweeps and the grace period; the `SessionRemoved` it emits is specified here.
- **transcripts** owns the JSONL tail utility behind `last_lines`; this segment owns which frames carry it.
- **daemon** owns the bind address, the port, and router construction; this segment only reads the bind address to decide whether `/ws` is available at all, and depends on the daemon injecting the true one (`DAEMON-012`).

## Relies on

- The loopback gate judges the bind address the daemon builds the router with (`daemon` § Bind address and port, DAEMON-012). Unpinned: the daemon does not pass its real address yet.
- `/ws` sits outside the Bearer middleware and checks its token against the same key (`auth` § Bearer middleware, AUTH-012). Pinned by `ws_upgrade_succeeds_with_valid_token_on_loopback` in `tests/ws_auth_tests.rs`.
- Session-bearing frames carry the registry's session record under its rules for absent values (`session-registry` § The `Session` record, REG-001 to REG-003). The omission of `last_lines` is pinned by `ws_snapshot_omits_last_lines_when_the_transcript_is_missing` in `tests/ws_last_lines_tests.rs`; the rest is unpinned.
- `last_lines` is the transcript preview read, and is left out when that read reports a missing file (`transcripts` § The transcript readers, TRANS-001, TRANS-005, TRANS-019). Pinned by the tests in `tests/ws_last_lines_tests.rs`.
- The ended sessions `SessionRemoved` announces during a registration are the ones the registry replaces (`session-registry` § Replacing the session a pane held before, REG-037, REG-040). Pinned by `clients_hear_of_the_removal_then_the_new_session` in `tests/session_replacement_tests.rs`.

## Decisions & Alternatives

| Decision | Chosen | Alternatives Considered | Rationale |
|----------|--------|------------------------|-----------|
| WebSocket auth mechanism | `?token=` query parameter, checked in the handler | Reuse the Bearer middleware; cookie auth | Browser `WebSocket` constructors cannot set request headers, so a header-authenticated `/ws` would be unreachable from the very clients it exists for. The token rides the URL and the loopback rule keeps it off the wire. |
| Availability rule | Loopback binds only; `403` otherwise | Allow any bind; warn only | A token in a URL is visible to packet capture and proxy logs. Restricting `/ws` to loopback makes the query-param compromise safe, in line with the HLD's local-only-and-enforce-it tenet. |
| Gate order | Loopback checked before token | Token first, then loopback | [inferred] The bind address is a deployment fact, not a secret; refusing early avoids doing key comparison work on a request that can never succeed. |
| Event delivery | In-process `tokio::sync::broadcast`, capacity 100 | Per-client mpsc queues; unbounded channel | One sender, N independent subscribers, each with its own cursor is exactly the broadcast primitive. A bounded ring means one stalled client cannot grow memory without limit. |
| Slow-consumer policy | Drop missed events, send a fresh snapshot | Disconnect the client; buffer indefinitely | State is small and fully re-derivable; a snapshot is both cheaper and more correct than replaying 100+ deltas, and keeps the client connected. |
| Snapshot subscription point | Subscribe while holding the state lock, read transcripts after releasing it | Subscribe after building the snapshot | Subscribing under the same lock acquisition that clones the map closes the gap where a mutation would be in neither the snapshot nor the stream. Transcript I/O stays outside the critical section. |
| `last_lines` population | Per-frame, server-side, on session-bearing frames only | Store `last_lines` on the session; send on every frame | Transcripts change constantly; a stored copy would be stale the moment it was written. Populating at send time costs one preview read per session in the frame but is always current. |
| Event serialization | Hand-written `serde_json::json!` in the handler | `#[derive(Serialize)]` with a tag on `StateEvent` | [inferred] The wire format (`event`/`data` envelope, `last_lines` injection, bare-id removal payload) does not match the enum's natural serde shape, and `last_lines` must be filled per subscriber. The cost is that the wire contract lives in the handler, not the type. |
| Socket direction | Read-only; client frames ignored | Accept client commands (subscribe filters, acks) | The daemon observes rather than controls (HLD non-goal); every mutation already has a REST endpoint, so a command channel would duplicate it. |

## Open Questions & Future Decisions

1. **Should `SessionUpdated` and `StateChanged` be one event?** Two shapes for "this session's state moved" forces every client to implement both paths. Merging them means picking one payload (id+state, or full session) for both producers.
2. **Should pin get its own event?** Reusing `StateChanged` for a pin toggle is indistinguishable from a real transition without diffing against prior state.
3. **Should idempotent hook calls broadcast at all?** Subscribers currently see `state_changed` frames for no-op transitions (see Behavioral Quirks); whether that is signal or noise is undecided.
4. **Should `StateEvent` carry its own serde derive?** Moving the wire contract onto the type would make it reviewable in one place, but requires solving the per-subscriber `last_lines` injection some other way.

### Deferred

1. **Answering client pings.** `WS-027` is not implemented and waits on `bts-rkm`, which replaces `/ws` with Server-Sent Events. SSE has no ping frames, so that move retires the spec. If `/ws` stays, the handler has to read the socket for pongs to go out.

## Technical Debt & Inconsistencies

- **The loopback gate never fires in the running daemon.** `ws_handler` reads the bind address from an `Extension` supplied at router-build time. `main.rs` resolves the configured bind address and hands it to the TCP listener, but builds the router with `build_authenticated_router`, which hardcodes `127.0.0.1` as the extension value. A daemon configured with `bind = "0.0.0.0"` therefore serves `/ws` on every interface while the handler believes it is loopback-served, and `WS-011` — the entire token-exposure mitigation for `WS-014`'s query-parameter auth — is unreachable in production. The gate logic itself is correct and exercised by `ws_loopback_tests.rs`, which uses `build_authenticated_router_with_bind_addr` to pass the real address; only the production wiring is wrong. The fix belongs to the daemon segment (`DAEMON-012`), which owns router construction; `WS-028` records this segment's requirement on it.
- The `session_updated` frame has never been observed over a real socket. `ws_streaming_tests.rs` covers snapshot, `session_added`, `session_removed`, and `state_changed`; `ws_broadcast_tests.rs` covers the enum variants and channel round-trip but omits `SessionUpdated`. Its wire encoding is unverified.
- There is no slow-consumer test. The `Lagged` branch — the whole lag-recovery behavior — is unexercised; nothing pins that a client 100+ events behind receives a snapshot rather than a disconnect.
- IPv6 loopback (`::1`) is untested. `ws_loopback_tests.rs` covers `0.0.0.0` → `403` and `127.0.0.1` → snapshot only; `::1` and a LAN IP are inferred from `IpAddr::is_loopback` rather than pinned.
- The `401` tests issue plain `GET`s rather than real upgrade handshakes, so the interaction between the token gate and the upgrade rejection is not covered.
- Token comparison is a plain `!=` on strings, not constant-time.
- Each streaming test reads exactly one frame, so a duplicated or spurious event would pass unnoticed; there is no two-clients-over-real-sockets test either.
- The wire contract is hand-serialized in `ws_handler` and duplicated between the initial snapshot and the lag-recovery snapshot — two `json!` sites that must be kept identical by hand.
- The anchor fields' always-present guarantee is enforced by tests on `GET /status` only; the WebSocket snapshot and `session_added` payloads are not checked for it despite serializing the same struct.

## Behavioral Quirks

- **A `state_changed` frame does not imply the state changed.** Idempotent `/notify` and `/state-update` calls still broadcast, and `/pin` broadcasts the *existing* state on every toggle. Clients that render transitions rather than values will show phantom activity.
- **`"unknown"` is a state string only on the wire.** `/pin` renders a `None` `current_state` as `"unknown"`; no other producer emits it and nothing can set it via the API.
- **A removal is a removal.** `session_removed` looks identical whether it came from `POST /session-remove`, from a new session replacing it on its pane, or from a reaper sweep of a dead process.
- **`last_lines` appears on some frames and not others.** A client that caches sessions from `snapshot` and patches them from `state_changed` will keep whatever tail it first received; only `session_added` and `session_updated` refresh it.
- **Disconnects are noticed lazily.** A quiet daemon holds a dead client's task open indefinitely, because the loop only learns about the disconnect when it tries to send.
- **The loopback gate, when reached, precedes auth entirely** — a non-loopback daemon answers `403` even with no token at all, never `401`. Reaching it requires a router built with the real bind address, which the running daemon does not do today.

## References

- `websocket-specs.md` — this segment's EARS specs (`WS-*`).
- `docs/intent/session-state/` — the transitions that trigger `StateChanged` and `SessionUpdated` (`SESS-*`).
- `docs/intent/session-registry/`, `docs/intent/reaper/` — the mutations behind `SessionAdded` and `SessionRemoved`.
- `docs/intent/auth/` — the Bearer middleware `/ws` bypasses.
- `docs/high-level-design.md` — the local-only tenet the loopback rule enforces.
- `src/routes.rs` (`ws_handler`), `src/models.rs` (`StateEvent`, `State::broadcast`), `src/lib.rs` (router wiring).
