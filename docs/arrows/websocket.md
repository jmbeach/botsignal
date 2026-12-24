# Arrow: websocket

The in-process event bus and the `GET /ws` endpoint that streams state changes to a connected client.

## Status

**MAPPED** - 2026-12-23. The LLD and 28 EARS specs were drafted from a line-by-line reading of `src/routes.rs::ws_handler`, `src/models.rs` (`StateEvent`, `State::broadcast`), and the router wiring in `src/lib.rs`. Four specs are open gaps, one of which (`WS-028`) is blocked on the daemon segment's `DAEMON-012`. Spec-to-test verification has not been run.

## References

### HLD
- `docs/high-level-design.md` — the local-only tenet the loopback rule enforces.

### LLD
- `docs/intent/websocket/websocket-design.md`

### EARS
- `docs/intent/websocket/websocket-specs.md` (28 specs)

### Tests
- `tests/state_poller_tests.rs`, `tests/pane_state_source_tests.rs` — poller-driven `SessionUpdated` emission
- `tests/ws_broadcast_tests.rs` — `StateEvent` enum shape and channel round-trip
- `tests/ws_last_lines_tests.rs` — `last_lines` population per frame
- `tests/ws_auth_tests.rs` — token gate
- `tests/ws_streaming_tests.rs` — snapshot, `session_added`, `session_removed`, `state_changed` frames
- `tests/ws_loopback_tests.rs` — loopback gate, using `build_authenticated_router_with_bind_addr` to pass a real bind address

### Code
- `src/routes.rs` (`ws_handler`)
- `src/models.rs` (`StateEvent`, `State::broadcast`)
- `src/reaper.rs`, `src/state_poller.rs` — `SessionRemoved` on a reap (`WS-005`) and `SessionUpdated` on a poll (`WS-009`)
- `src/lib.rs` (`build_authenticated_router_with_bind_addr`, router wiring)

## Architecture

**Purpose:** Give a connected client (dashboard, CLI) a live, gapless view of session state without polling `GET /status` — send the current world once on connect, then stream only what changes.

**Key Components:**
1. Event bus — a `tokio::sync::broadcast::Sender<StateEvent>` on `State`, capacity 100, fire-and-forget (a "no receivers" send error is discarded).
2. `StateEvent` (`src/models.rs`) — four variants (`SessionAdded`, `SessionRemoved`, `StateChanged`, `SessionUpdated`), `Clone + Debug` but not `Serialize`; the wire JSON is hand-written.
3. `ws_handler` (`src/routes.rs`) — three gates in order (loopback, token, upgrade), then a snapshot frame, then a forwarding loop over the broadcast receiver.
4. Lag recovery — a `Lagged(n)` receive result triggers a fresh full snapshot rather than a replay or a disconnect.

## EARS Coverage

| Category | Spec IDs | Implemented | Deferred | Gaps |
|----------|----------|-------------|----------|------|
| Event bus | WS-001 to WS-002 | 2 | 0 | 0 |
| Event emission | WS-003 to WS-009 | 7 | 0 | 0 |
| `GET /ws` admission | WS-010 to WS-014, WS-028 | 4 | 0 | 2 |
| Initial snapshot | WS-015 to WS-017 | 3 | 0 | 0 |
| Streamed event frames | WS-018 to WS-022 | 4 | 0 | 1 |
| Lag recovery and lifecycle | WS-023 to WS-027 | 4 | 0 | 1 |

**Summary:** 24 of 28 specs implemented; 0 deferred; 4 open gaps.

## Key Findings

1. **The loopback gate never fires in the running daemon** — `WS-011` and `WS-028` are open together. `ws_handler` reads the bind address from a router-wide `Extension`, but `main.rs` builds the router with `build_authenticated_router`, which hardcodes `127.0.0.1` as that extension's value regardless of the daemon's actual configured bind. A daemon started with `bind = "0.0.0.0"` therefore serves `/ws` on every interface while the handler still believes it is loopback-only, making `WS-011` — the entire token-exposure mitigation for `WS-014`'s query-parameter auth — unreachable in production. The gate logic itself is correct: `tests/ws_loopback_tests.rs` exercises it via `build_authenticated_router_with_bind_addr`, which does accept a real address. The fix is owned by the daemon segment as `DAEMON-012`; this segment's `WS-028` records the dependency, and the daemon arrow (`docs/arrows/daemon.md`) lists unblocking `WS-011`/`WS-028` as its own Must-Fix item.
2. **`session_updated` has never been observed over a real socket** — `WS-021` is open. `tests/ws_streaming_tests.rs` covers `snapshot`, `session_added`, `session_removed`, and `state_changed`; `tests/ws_broadcast_tests.rs` covers the `StateEvent` enum and channel round-trip but omits `SessionUpdated`. The frame's wire encoding is read off `ws_handler` rather than pinned by a passing assertion.
3. **Lag recovery has no test** — `WS-023` is open. The `Lagged(n)` branch, which sends a fresh snapshot instead of replaying missed events or disconnecting, is entirely unexercised; nothing pins that a client more than 100 events behind actually receives a resynchronizing snapshot rather than silently stalling or dropping.
4. **IPv6 loopback is untested** — `tests/ws_loopback_tests.rs` covers `0.0.0.0` → `403` and `127.0.0.1` → snapshot only. `::1` and a LAN IP are inferred from `IpAddr::is_loopback`'s documented behavior rather than pinned by a test, even though `WS-010` explicitly claims IPv6 loopback support.
5. **The `401` tests bypass the real upgrade handshake** — token-gate tests issue plain `GET`s rather than genuine WebSocket upgrade requests, so the interaction between the token gate and axum's upgrade rejection (`WS-012` vs. the fall-through in `WS-013`) is not covered end to end.
6. **Token comparison is a plain `!=` on strings**, not constant-time, although the Bearer middleware compares the same key in constant time (`AUTH-018`).
7. **No two-client or duplicate-event test exists** — each streaming test reads exactly one frame from one connection, so a duplicated or spurious event on the bus, or divergent behavior between two simultaneous subscribers, would pass unnoticed.
8. **The wire contract is hand-duplicated** — the snapshot's `json!` construction and the lag-recovery snapshot's `json!` construction are two separate call sites in `ws_handler` that must be kept identical by hand; nothing enforces that they stay in sync.
9. **The anchor fields' always-present guarantee is untested on this segment's frames** — existing tests pin it for `GET /status` only; the `/ws` `snapshot` and `session_added` payloads serialize the same `Session` struct but are not checked for the same invariant.
10. **A `state_changed` frame does not imply the state changed** (documented behavioral quirk, not a gap) — idempotent `/notify` and `/state-update` calls still broadcast, and `/pin` broadcasts the session's unchanged current state on every toggle, so a client that renders transitions rather than values will show phantom activity.
11. **Pings are probably never answered** — `WS-027` is marked implemented, but `tungstenite` queues a pong only while the socket is being read, and `ws_handler` never reads it (`WS-024`). Found by reading the library source; no test sends a ping.
12. **`WS-016` and the code disagree on a missing transcript** — the spec says `last_lines` is `null`; `Session` skips the field when it is `None`, so the frame omits the key, as `REG-003` and `REG-019` require. No test covers a missing transcript on `/ws`.

## Work Required

### Must Fix
1. `WS-011` / `WS-028` — blocked on `DAEMON-012` (daemon segment): once the router is built with the address the daemon actually listens on, the loopback gate becomes reachable in production. This segment cannot close either spec on its own.
2. `WS-021` — add a test that drives a poller-produced `SessionUpdated` event through a real socket and asserts the `session_updated` frame shape, since today it is unverified end to end.
3. `WS-023` — add a slow-consumer test that forces a `Lagged` receive result and asserts the client receives a fresh `snapshot` frame rather than a disconnect or silent gap.

### Should Fix
4. Add IPv6 loopback (`::1`) and LAN-IP coverage to `tests/ws_loopback_tests.rs` so `WS-010`'s IPv6 claim is pinned rather than inferred.
5. Replace the plain-`GET` `401` tests with real upgrade handshakes so the token gate is verified against the actual request shape `WS-012`/`WS-013` describe.
6. Move token comparison to a constant-time comparison, consistent with treating the token as a credential.
7. Add a two-client test to catch duplicated or divergent event delivery.
8. `WS-027` — send a ping over a real socket in a test, then either read the socket so pongs go out or drop the spec.
9. `WS-016` — settle whether an unavailable `last_lines` is omitted or `null`, together with `REG-019`.

### Nice to Have
10. Factor the two hand-written `json!` snapshot sites in `ws_handler` into one function so the initial and lag-recovery snapshots cannot drift apart.
11. Extend the anchor-fields-always-present test coverage to the `/ws` `snapshot` and `session_added` payloads.
12. Revisit the open questions in the LLD: whether `SessionUpdated` and `StateChanged` should collapse into one event shape, whether pin toggles deserve their own event, and whether idempotent hook calls should broadcast at all.
