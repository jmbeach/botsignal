# Arrow: reaper

The background liveness sweep that removes sessions whose processes are gone, behind a two-strike grace period.

## Status

**MAPPED** - 2026-08-02. The LLD and 17 EARS specs were drafted from a line-by-line reading of `reaper.rs`. One open gap (REAP-007), which is the difference between the segment's stated intent and what it actually checks. Spec-to-test verification has not been run.

## References

### HLD
- `docs/high-level-design.md` — the `reaper` (REAP) row of the segment table; mechanism 3 (process/pane discovery as recovery) and the rebuild-don't-persist tenet.

### LLD
- `docs/intent/reaper/reaper-design.md`

### EARS
- `docs/intent/reaper/reaper-specs.md` (17 specs)

### Tests
- `tests/reaper_tests.rs` — liveness rules and the grace period, driven through `run_sweep_shared`
- `tests/reaper_integration_tests.rs` — sweeps against a populated session map

### Code
- `src/reaper.rs`
- `src/main.rs` (spawn point)
- `src/models.rs` (`stale_candidates`)

## Architecture

**Purpose:** Keep `GET /status` honest when a session ends without firing a `SessionEnd` hook, without removing a session that is merely quiet.

**Key Components:**
1. `spawn_reaper` — a background task sleeping 30 seconds before each sweep, for the lifetime of the process.
2. One process enumeration per sweep, shared across every liveness comparison in that sweep.
3. Liveness by cwd string equality against the enumerated processes' working directories.
4. The two-strike grace period — `stale_candidates` records a first strike; a second consecutive strike removes; any alive sweep clears the record.
5. `SessionRemoved` broadcast on removal, through the same path as `POST /session-remove`.

## EARS Coverage

| Category | Spec IDs | Implemented | Deferred | Gaps |
|----------|----------|-------------|----------|------|
| Sweep loop | REAP-001 to REAP-003 | 3 | 0 | 0 |
| Liveness detection | REAP-004 to REAP-007 | 3 | 0 | 1 |
| Grace period and removal | REAP-008 to REAP-012 | 5 | 0 | 0 |
| Logging | REAP-013 to REAP-017 | 5 | 0 | 0 |

**Summary:** 16 of 17 specs implemented; 1 open gap; none deferred.

## Key Findings

1. **tmux pane disappearance is not a staleness signal.** The intent is that a session whose `tmux_pane` has left `tmux list-panes` becomes a stale candidate; the implementation checks cwd only and never consults tmux. A session whose pane was closed while a sibling process keeps its directory alive is never reaped (`REAP-007`).
2. **Being alive is a property of a directory, not of a process.** Two sessions in one repository are indistinguishable to the reaper: kill one and both stay listed (`REAP-004`, `REAP-005`). This is the direct consequence of the cwd-equality design.
3. **Pinned sessions are reaped** — neither handled nor tested; no test anywhere exercises a pinned session against a sweep. `REAP-012` records this as intended, but the registry's LLD flags the same behaviour as a surprise.
4. **The first sweep happens 30 seconds after startup, not at startup** — `spawn_reaper` sleeps before its first iteration, so a daemon restarted after a crash shows dead sessions discovered from session files for up to 90 seconds before they clear (`REAP-002`).
5. **A flapping session is never reaped** — one that alternates stale/alive on successive sweeps has its candidacy cleared every other sweep and survives indefinitely (`REAP-010`).
6. **`spawn_reaper` itself is untested** — coverage stops at `run_sweep_shared`, which the integration test calls directly, so the interval, the pre-sweep sleep, and the enumerate-then-sweep pairing (`REAP-001` to `REAP-003`) are unexercised.
7. **Two counters in the sweep summary are wrong or accidentally right** — `sessions_checked` is read after removals, so it under-counts by the number removed; and `newly_stale_candidates` counts loop iterations rather than set insertions, discarding `HashSet::insert`'s return value. It is correct only because removals are computed first, and goes silently wrong if that ordering changes (`REAP-017`).
8. **Candidacy for externally removed sessions is cleaned only incidentally** — when `/session-remove` deletes a stale candidate, the entry survives until the next sweep's recovery pass drops it for not being in the stale set. A session re-registered under the same id in between inherits a strike it did not earn.
9. **The 30-second interval is a bare literal** in `spawn_reaper`, configurable nowhere.
10. **`stale_candidates` is not visible through any endpoint** — there is no way to ask whether a session is one strike from deletion; the only signal is the debug log, which is emitted unconditionally per session per sweep.

## Work Required

### Must Fix
1. REAP-007 — consult `tmux list-panes` for sessions carrying a `tmux_pane`, so a closed pane is reaped even when a sibling process keeps its directory alive. This is the segment's stated intent and the only open gap.

### Should Fix
2. Fix the two sweep-summary counters: read `sessions_checked` before removals, and count `HashSet::insert`'s return value rather than loop iterations.
3. Clear a stale candidacy explicitly when `/session-remove` deletes a session, so a re-registered session does not inherit a strike.
4. Test `spawn_reaper` — the interval, the pre-sweep sleep, and the enumerate-then-sweep pairing have no coverage.
5. Cover the pinned-session-against-a-sweep interaction, whichever way `REAP-012` is decided.

### Nice to Have
6. Make the 30-second interval a named constant, and consider making it configurable.
7. Consider a first sweep sooner after startup, so a crash-restarted daemon clears dead sessions faster than 90 seconds.
8. Gate the per-session debug log, or expose `stale_candidates` through an endpoint so operators have a signal other than the log.
