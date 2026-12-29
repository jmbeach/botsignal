# Arrow: session-state

The `current_state` values, the hook and poller transitions that write them, choosing the pane or the transcript per session, fallback transcript inference, and the state-change anchor pair.

## Status

**MAPPED** - 2026-12-23. The LLD and EARS specs were drafted from a line-by-line reading of the transition handlers, the poller, and `infer_session_state`. Spec-to-test verification has not been run. The pane-primary state source (bts-2p0) is implemented: every spec in the segment is `[x]`.

## References

### HLD
- `docs/high-level-design.md` — the `session-state` (SESS) row of the segment table; mechanisms 1 to 3 (hook fast path, pane reading, transcript reading) and the "hooks are the fast path, never the only path" tenet.

### LLD
- `docs/intent/session-state/session-state-design.md`

### EARS
- `docs/intent/session-state/session-state-specs.md` (47 specs)

### Tests
- `tests/infer_session_state_tests.rs` — the inference rules, the largest test file in the segment
- `tests/session_state_tests.rs`, `tests/state_update_tests.rs` — hook-driven transitions
- `tests/state_poller_tests.rs` — the poll loop and its mtime skip
- `tests/pane_state_source_tests.rs` — the pane-or-transcript choice, the hook grace window, pane ownership, changing panes, permission mode from the pane, registration and discovery readings, source logging, and the poller's timing
- `tests/anchor_notify_tests.rs`, `tests/anchor_state_update_tests.rs`, `tests/anchor_state_poller_tests.rs`, `tests/anchor_discovery_tests.rs` — the anchor shift on each of the four producers
- `tests/anchor_failed_read_tests.rs` — the anchor kept when the transcript read does not complete, for `/notify`, `/state-update` and the poller
- `tests/suppress_notify_integration_tests.rs` — a suppressed notification still moves the state (`SESS-005`)
- `tests/session_replacement_tests.rs` — the anchors a session keeps when it registers again, the state it keeps when a hook is handled meanwhile, and the pane it keeps when that registration is overtaken
- `tests/status_anchor_tests.rs` — both anchor fields always present in `GET /status`

### Code
- `src/routes.rs` (`notify`, `state_update`, the compare-and-retry anchor blocks; `store_registered`, which keeps the anchors of a session registering again, and the state of a hook handled meanwhile, and gives up the pane it left)
- `src/state_poller.rs` (`poll_state_shared`, `register_discovered`; `shift_anchors`, which every state change goes through)
- `src/models.rs` (`SessionTracking`, `State::pane_reader`)
- `src/process_discovery.rs` (`infer_session_state`)
- `src/reaper.rs` (`run_sweep`) — releasing a reaped session's pane (`SESS-030`)

## Architecture

**Purpose:** Keep every session's state correct whether or not its hooks are wired, by treating hook events as the fast path and polling as the converging check: the pane where one is readable, the transcript otherwise.

**Key Components:**
1. The state set — `active`, `idle`, `waiting_for_user`, `waiting_for_permission`, plus a nullable field for sessions inserted without inference.
2. Hook transitions — `/notify` maps `notification_type` to a state; `/state-update` writes one directly.
3. `infer_session_state` — scans the transcript backwards past streaming and meta entries to the last meaningful one, reading a 128 KB tail.
4. The state poller — every 2 seconds, reads each owned pane, falling back to transcript inference (mtime-gated) when there is no readable pane; a 3-second grace window after hook writes.
5. The anchor pair — `prev_state_change_message_uuid` / `last_state_change_message_uuid`, shifted on every real transition, which the activity-window endpoint reads. `last` keeps its value when the transcript read does not complete.

## EARS Coverage

| Category | Spec IDs | Implemented | Deferred | Gaps |
|----------|----------|-------------|----------|------|
| State model & registration | SESS-002, SESS-003, SESS-011, SESS-049 | 4 | 0 | 0 |
| Hook-driven transitions | SESS-005 to SESS-010, SESS-042 | 7 | 0 | 0 |
| Transcript inference (fallback) | SESS-004, SESS-012 to SESS-017 | 7 | 0 | 0 |
| State poller | SESS-018, SESS-019, SESS-033, SESS-040, SESS-041, SESS-043, SESS-044 | 7 | 0 | 0 |
| State source selection | SESS-023 to SESS-027, SESS-034, SESS-036 to SESS-038, SESS-046, SESS-047 | 11 | 0 | 0 |
| Pane ownership | SESS-028 to SESS-030, SESS-039, SESS-045, SESS-048 | 6 | 0 | 0 |
| Permission mode from the pane | SESS-031, SESS-035 | 2 | 0 | 0 |
| Bookkeeping | SESS-032 | 1 | 0 | 0 |
| State-change anchors | SESS-001, SESS-050 | 2 | 0 | 0 |

**Summary:** 47 of 47 specs implemented; no open gaps.

## Key Findings

1. **A fallback session can stay `active` forever.** On the transcript fallback, a session whose last meaningful entry is a user message reads `active` until the transcript changes. Sessions with a readable pane are not affected; the fallback's known misreadings are accepted (`docs/decisions/pane-output-drives-session-state.md`).
2. **The anchor names read backwards.** Consumers wanting "messages since the last state change" must read `prev_state_change_message_uuid`; `last_…` is the newest anchor and becomes `prev` on the next shift. Reading the wrong one returns a nearly empty response, silently. The activity-window docs and specs are written accordingly.
3. **The compare-and-retry anchor blocks are duplicated and ABA-blind** — roughly 50 near-identical lines in `notify` and `state_update` (`routes.rs`), and a value that changed away and back between snapshot and re-check is invisible to the race re-check.
4. **Poller failures are silent** — `stat()`/mtime errors and sessions vanishing between phases are swallowed with no logging, so a permanently unreadable transcript is invisible.
5. **A dropped apply also drops its mtime**, so `last_updated` stays behind and the next tick redoes the inference.
6. **`last_updated` means "last hook or poll touched me", not "last state change"** — idempotent same-state calls refresh it and still broadcast a `StateChanged` (`SESS-010`), and the poller writes the transcript mtime for a change it took from the transcript but the current time for one it took from the pane (`REG-025`).
7. **Two producers, two event types** — hook transitions broadcast `StateChanged`, poller transitions broadcast `SessionUpdated` with the full session. A client must handle both shapes.

## Work Required

### Should Fix
1. Factor the duplicated compare-and-retry anchor block in `notify` and `state_update` into one helper, and decide whether the ABA blindness matters.
2. Log poller failures — mtime errors and vanished sessions are currently indistinguishable from a healthy quiet tick.
3. Carry the computed mtime through a dropped apply so the next tick does not redo the inference.

### Nice to Have
4. Consider renaming the anchor pair, or documenting the naming prominently at every consumer, since reading the wrong field fails silently.
