# Arrow: session-state

The `current_state` values, the hook and poller transitions that write them, transcript inference, and the state-change anchor pair.

## Status

**MAPPED** - 2026-12-23. The LLD and 22 EARS specs were drafted from a line-by-line reading of the transition handlers, the poller, and `infer_session_state`. No open gaps; three deferred specs cover staleness detection, whose absence is one of the HLD's own falsification signals. Spec-to-test verification has not been run.

## References

### HLD
- `docs/high-level-design.md` — the `session-state` (SESS) row of the segment table; mechanisms 1 and 2 (hook fast path, transcript inference) and the "hooks are the fast path, never the only path" tenet.

### LLD
- `docs/intent/session-state/session-state-design.md`

### EARS
- `docs/intent/session-state/session-state-specs.md` (22 specs)

### Tests
- `tests/infer_session_state_tests.rs` — the inference rules, the largest test file in the segment
- `tests/session_state_tests.rs`, `tests/state_update_tests.rs` — hook-driven transitions
- `tests/state_poller_tests.rs` — the poll loop and its mtime skip
- `tests/anchor_notify_tests.rs`, `tests/anchor_state_update_tests.rs`, `tests/anchor_state_poller_tests.rs`, `tests/anchor_discovery_tests.rs` — the anchor shift on each of the four producers
- `tests/status_anchor_tests.rs` — both anchor fields always present in `GET /status`

### Code
- `src/routes.rs` (`notify`, `state_update`, the compare-and-retry anchor blocks)
- `src/state_poller.rs`
- `src/process_discovery.rs` (`infer_session_state`)

## Architecture

**Purpose:** Keep every session's state correct whether or not its hooks are wired, by treating hook events as the fast path and transcript inference as the converging safety net.

**Key Components:**
1. The state set — `active`, `idle`, `waiting_for_user`, `waiting_for_permission`, plus a nullable field for sessions inserted without inference.
2. Hook transitions — `/notify` maps `notification_type` to a state; `/state-update` writes one directly.
3. `infer_session_state` — scans the transcript backwards past streaming and meta entries to the last meaningful one, reading a 128 KB tail.
4. The state poller — re-infers every 5 seconds, skipping sessions whose transcript mtime is not newer than `last_updated`.
5. The anchor pair — `prev_state_change_message_uuid` / `last_state_change_message_uuid`, shifted on every real transition, which the activity-window endpoint reads.

## EARS Coverage

| Category | Spec IDs | Implemented | Deferred | Gaps |
|----------|----------|-------------|----------|------|
| State model & registration | SESS-002 to SESS-003 | 2 | 0 | 0 |
| Hook-driven transitions | SESS-005 to SESS-010 | 6 | 0 | 0 |
| Transcript inference | SESS-004, SESS-011 to SESS-017 | 8 | 0 | 0 |
| State poller | SESS-018 to SESS-019 | 2 | 0 | 0 |
| State-change anchors | SESS-001 | 1 | 0 | 0 |
| Staleness detection | SESS-020 to SESS-022 | 0 | 3 | 0 |

**Summary:** 19 of 19 active specs implemented; 3 deferred; no open gaps.

## Key Findings

1. **An abandoned session stays `active` forever.** Staleness detection is deferred (`SESS-020` to `SESS-022`), yet `docs/high-level-design.md` lists "`GET /status` shows a session as `active` that has been idle for minutes" as a falsification signal for the whole product. The deferral and the success metric contradict each other.
2. **The anchor names read backwards.** Consumers wanting "messages since the last state change" must read `prev_state_change_message_uuid`; `last_…` is the newest anchor and becomes `prev` on the next shift. Reading the wrong one returns a nearly empty response, silently. The activity-window docs and specs are written accordingly.
3. **`session_add` overwrites a session wholesale**, resetting both anchors and the registry's `pinned` flag, so a re-fired `SessionStart` hook silently discards the activity window (see `REG-028` in `session-registry.md`).
4. **The compare-and-retry anchor blocks are duplicated and ABA-blind** — roughly 50 near-identical lines in `notify` and `state_update` (`routes.rs`), and a value that changed away and back between snapshot and re-check is invisible to the race re-check.
5. **`read_last_message_uuid` scans the entire transcript on every real transition** — the one full-file read on a hot path, against inference's 128 KB tail next to it. Tracked in the transcripts segment as `TRANS-013`.
6. **Poller failures are silent** — `stat()`/mtime errors and sessions vanishing between phases are swallowed with no logging, so a permanently unreadable transcript is invisible.
7. **A dropped apply also drops its mtime**, so `last_updated` stays behind and the next tick redoes the inference.
8. **`last_updated` means "last hook or poll touched me", not "last state change"** — idempotent same-state calls refresh it and still broadcast a `StateChanged` (`SESS-010`), and the poller writes the transcript mtime rather than wall-clock now (`REG-025`).
9. **Two producers, two event types** — hook transitions broadcast `StateChanged`, poller transitions broadcast `SessionUpdated` with the full session. A client must handle both shapes.
10. **The doc comment on `infer_session_state` claims a 16 KB tail; the code reads 128 KB** — and `TRANS-012` documents the 128 KB figure.
11. **`state_poller::testing` exports a legacy 3-tuple apply helper** beside the current 4-tuple one, and `check_transcripts_pub` discards the anchor it computed, so the anchor path is not observable end-to-end through the test seams.
12. **The LLD and the code disagree on when the poller drops an update.** The LLD says the apply phase compares `current_state` with the phase-1 snapshot and drops the update if any concurrent writer moved it. `apply_state_updates` drops it only when the stored state already equals the inferred one, so a hook that moved the session to a third state is overwritten. No spec settles which is intended.

## Work Required

### Must Fix
1. Re-decide the staleness trio (`SESS-020` to `SESS-022`). Either implement it or record in the HLD why the falsification signal it addresses is acceptable.

### Should Fix
2. Factor the duplicated compare-and-retry anchor block in `notify` and `state_update` into one helper, and decide whether the ABA blindness matters.
3. Log poller failures — mtime errors and vanished sessions are currently indistinguishable from a healthy quiet tick.
4. Carry the computed mtime through a dropped apply so the next tick does not redo the inference.
5. Correct the `infer_session_state` doc comment to 128 KB.
6. Decide the poller's apply-phase drop rule, specify it, and align the LLD or the code.

### Nice to Have
7. Remove the legacy 3-tuple testing helper and let `check_transcripts_pub` surface its anchor, so the anchor path is observable end-to-end.
8. Consider renaming the anchor pair, or documenting the naming prominently at every consumer, since reading the wrong field fails silently.
