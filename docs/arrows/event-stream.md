# Arrow: event-stream

The in-process event bus and the `GET /events` endpoint that sends each change to a connected client as a Server-Sent Event.

## Status

**MAPPED** - 2026-12-31. All 35 specs are implemented. Each has a test that cites it, but the structural spec-to-test verification has not been run.

## References

### HLD
- `docs/high-level-design.md` — the local-only tenet, and rebuild-don't-persist, which the snapshot follows.

### LLD
- `docs/intent/event-stream/event-stream-design.md`
- `docs/intent/event-stream/decisions/live-updates-over-server-sent-events.md`

### EARS
- `docs/intent/event-stream/event-stream-specs.md` (35 specs)

### Tests
- `tests/stream_events_tests.rs` — what a client is sent, and which requests are announced, over real connections
- `tests/stream_lifecycle_tests.rs` — the snapshot's handover to live events, falling behind, slow transcripts, idling and ending
- `tests/stream_auth_tests.rs` — the key, the bind address, and browser access
- `tests/stream_last_lines_tests.rs` — the transcript preview in events, and that a snapshot matches `GET /status`
- `tests/stream_broadcast_tests.rs` — the event bus and the `StateEvent` variants
- `tests/daemon_shutdown_tests.rs` — an open stream ends when the real daemon is stopped
- `tests/state_poller_tests.rs`, `tests/pane_state_source_tests.rs` — `SessionUpdated` from the poller (`STREAM-009`)
- `tests/session_replacement_tests.rs` — `SessionRemoved` for a session replaced on its pane (`STREAM-029`, `STREAM-031`)
- `tests/reaper_integration_tests.rs` — `SessionRemoved` from the reaper (`STREAM-005`)
- `tests/event_stream_support/mod.rs` — a client for `GET /events`

### Code
- `src/event_stream.rs` — the endpoint and `end_streams_after`
- `src/models.rs` (`StateEvent`, `State::broadcast`, `State::streams_ending`)
- `src/lib.rs` (`build_authenticated_router`) — the route and browser access
- `src/routes.rs`, `src/reaper.rs`, `src/state_poller.rs` — where changes are announced

## Architecture

**Purpose:** Give a connected client (a dashboard) a live, gapless view of the sessions without polling `GET /status`: everything once on connect, then only what changes.

**Key Components:**
1. Event bus — a `tokio::sync::broadcast::Sender<StateEvent>` on `State`, capacity 100. Announcing never blocks or fails.
2. `StateEvent` — a session was added, updated or removed. An update carries the whole session, whatever changed.
3. `GET /events` — a snapshot, then one event per change, behind the same Bearer check as every other endpoint.
4. Falling behind — a client that missed an event is sent a new snapshot in place of its backlog.
5. `State::streams_ending` — a flag every stream watches, set when the daemon is told to stop.

## EARS Coverage

| Category | Spec IDs | Implemented | Deferred | Gaps |
|----------|----------|-------------|----------|------|
| Event bus | STREAM-001, STREAM-002 | 2 | 0 | 0 |
| Announcing changes | STREAM-003 to STREAM-009, STREAM-029 to STREAM-031 | 10 | 0 | 0 |
| `GET /events` | STREAM-032 to STREAM-037 | 6 | 0 | 0 |
| Snapshot | STREAM-015, STREAM-017 | 2 | 0 | 0 |
| Events after the snapshot | STREAM-016, STREAM-018, STREAM-019, STREAM-021, STREAM-022, STREAM-043 | 6 | 0 | 0 |
| Falling behind | STREAM-023, STREAM-045 | 2 | 0 | 0 |
| How a stream ends | STREAM-025, STREAM-038 to STREAM-040 | 4 | 0 | 0 |
| Browser access | STREAM-041, STREAM-042, STREAM-044 | 3 | 0 | 0 |

**Summary:** 35 of 35 specs implemented; none deferred.

## Key Findings

1. **No test uses a real browser** — browser access is tested by its response headers.
2. **Each client reads the transcript preview for itself**, once per event. Cheap for one or two dashboards; an open question in the LLD.

## Work Required

### Nice to Have
1. Read each event's transcript preview once and share it, if many clients ever connect.
