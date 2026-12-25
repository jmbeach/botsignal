# Arrow: reaper

The background liveness sweep that removes sessions whose processes are gone, behind a two-strike grace period.

## Status

**MAPPED** - 2026-08-02. The LLD and 26 EARS specs describe pid-first liveness with a canonical-cwd fallback, and all 26 are implemented. Spec-to-test verification has not been run.

## References

### HLD
- `docs/high-level-design.md` — the `reaper` (REAP) row of the segment table; mechanism 4 (process/pane discovery as recovery) and the rebuild-don't-persist tenet.

### LLD
- `docs/intent/reaper/reaper-design.md`

### EARS
- `docs/intent/reaper/reaper-specs.md` (26 specs)

### Tests
- `tests/reaper_tests.rs` — liveness rules, canonical-path comparison, the logs, and the grace period, driven through `run_sweep_shared` (and `run_sweep` for the unlocked canonicalization); failed listings, through `sweep_listing` (`REAP-023` / `REAP-024`), and what is reported about them (`REAP-025` to `REAP-027`)
- `tests/reaper_integration_tests.rs` — sweeps against a populated session map, including a session re-registered mid-sweep or during a skipped sweep
- `tests/claude_ancestor_tests.rs` — a hook-registered session swept against the real process table while its Claude process runs and after it exits

### Code
- `src/reaper.rs`
- `src/main.rs` (spawn point)
- `src/models.rs` (`stale_candidates`)
- `src/process_discovery.rs` (`enumerate_claude_processes`, whose logging is `REAP-015`)

## Architecture

**Purpose:** Keep `GET /status` honest when a session ends without firing a `SessionEnd` hook, without removing a session that is merely quiet.

**Key Components:**
1. `spawn_reaper` — a background task sleeping 30 seconds before each sweep, for the lifetime of the process.
2. One process enumeration per sweep, shared across every liveness comparison in that sweep.
3. Liveness by the session's pid against the enumerated processes, falling back to canonical working directory for sessions with no pid.
4. The two-strike grace period — `stale_candidates` records a first strike; a second consecutive strike removes; any alive sweep, registration, or explicit removal clears the record.
5. `SessionRemoved` broadcast on removal, through the same path as `POST /session-remove`.

## EARS Coverage

| Category | Spec IDs | Implemented | Deferred | Gaps |
|----------|----------|-------------|----------|------|
| Sweep loop | REAP-001 to REAP-003, REAP-023 to REAP-024 | 5 | 0 | 0 |
| Liveness detection | REAP-004 to REAP-006, REAP-018 to REAP-022 | 8 | 0 | 0 |
| Grace period and removal | REAP-008 to REAP-012 | 5 | 0 | 0 |
| Logging | REAP-013 to REAP-017, REAP-025 to REAP-027 | 8 | 0 | 0 |

**Summary:** 26 of 26 specs implemented; no open gaps; none deferred.

## Key Findings

1. **Without a pid, being alive is a property of a directory.** Two pid-less sessions in one repository are indistinguishable to the reaper: kill one and both stay listed (`REAP-005`). This is the accepted cost of the fallback.
2. **Pinned sessions are reaped** — neither handled nor tested; no test anywhere exercises a pinned session against a sweep. `REAP-012` records this as intended, but the registry's LLD flags the same behaviour as a surprise.
3. **The first sweep happens 30 seconds after startup, not at startup** — `spawn_reaper` sleeps before its first iteration, so a daemon restarted after a crash shows dead sessions discovered from session files for up to 90 seconds before they clear (`REAP-002`).
4. **A flapping session is never reaped** — one that alternates stale/alive on successive sweeps has its candidacy cleared every other sweep and survives indefinitely (`REAP-010`).
5. **`spawn_reaper` itself is untested** — coverage stops at `sweep_listing` and `run_sweep_shared`, which the tests call directly, so the interval, the pre-sweep sleep, the enumerate-then-sweep pairing (`REAP-001` to `REAP-003`), and the writing of a listing report to stderr are unexercised.
6. **Two counters in the sweep summary are wrong or accidentally right** — `sessions_checked` is read after removals, so it under-counts by the number removed; and `newly_stale_candidates` counts loop iterations rather than set insertions, discarding `HashSet::insert`'s return value. It is correct only because removals are computed first, and goes silently wrong if that ordering changes (`REAP-017`).
7. **The 30-second interval is a bare literal** in `spawn_reaper`, configurable nowhere.
8. **`stale_candidates` is not visible through any endpoint** — there is no way to ask whether a session is one strike from deletion; the only signal is the debug log, which is emitted unconditionally per session per sweep.

## Work Required

### Should Fix
1. Fix the two sweep-summary counters: read `sessions_checked` before removals, and count `HashSet::insert`'s return value rather than loop iterations.
2. Test `spawn_reaper` — the interval, the pre-sweep sleep, and the enumerate-then-sweep pairing have no coverage.
3. Cover the pinned-session-against-a-sweep interaction, whichever way `REAP-012` is decided.

### Nice to Have
4. Make the 30-second interval a named constant, and consider making it configurable.
5. Consider a first sweep sooner after startup, so a crash-restarted daemon clears dead sessions faster than 90 seconds.
6. Gate the per-session debug log, or expose `stale_candidates` through an endpoint so operators have a signal other than the log.
