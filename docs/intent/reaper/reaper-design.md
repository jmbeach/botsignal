---
parent: high-level-design
prefix: REAP
---

# Reaper

## Context and Current State

The session map is built from machine reality and never persisted, but nothing in the
hook path guarantees a session is ever unregistered: a `SessionEnd` hook can be unwired,
a terminal can be closed, a `claude` process can be killed, and the daemon would go on
reporting that session in `GET /status` forever. The reaper is the garbage collector that
closes that gap — a background task that periodically compares the session map against
the set of running Claude processes and removes the sessions that no longer have one.

It is the third of the HLD's three mechanisms (process/pane discovery) running in its
recovery role: discovery adds what the daemon missed at startup, the reaper subtracts
what has since died.

Implementation is `src/reaper.rs`, spawned from `src/main.rs` immediately after startup
discovery and before the state poller. The module is four functions layered so the
decision logic is testable without a clock or a process table:

| Function | Role |
|---|---|
| `check_session_liveness(&sessions, &[ProcessInfo]) -> HashSet<String>` | Pure: which session IDs currently look dead |
| `run_sweep(&mut State, &[ProcessInfo])` | One sweep against owned state: candidate bookkeeping, removals, broadcasts, logging |
| `run_sweep_shared(&AppState, &[ProcessInfo])` | Locks the shared state and calls `run_sweep` |
| `spawn_reaper(AppState)` | The 30-second loop: sleep, enumerate processes, sweep |

The grace-period bookkeeping lives on `State` as `stale_candidates: HashSet<String>`
(session-registry owns the field; the reaper is its only reader and writer).

## Liveness: current-working-directory equality

A session is considered alive when its `cwd` is byte-for-byte equal to the `cwd` of some
process in the enumeration the sweep was handed. The check builds a `HashSet<&str>` of
process cwds once per sweep and tests each session against it. There is no PID
involvement: `Session` carries no process id, so the cwd string is the only join key
available between a registered session and a running process.

A session whose `cwd` is `None` is treated as stale. This is deliberate and documented on
the function: a session the daemon cannot place on disk cannot be proven alive, and the
two-sweep grace period keeps the cost of being wrong at roughly a minute of visibility.

The consequences of string equality are load-bearing enough to state plainly:

- Two sessions in the same directory are both alive whenever *one* process is running
  there, so a session that dies alongside a surviving sibling is never reaped.
- Any path spelling difference — a symlinked project root, macOS's `/private` prefix on
  `/tmp`, a trailing slash — reads as "no matching process" and reaps a live session
  after two sweeps.

Neither is compensated for anywhere; there is no normalization step on either side of the
comparison.

## The sweep and the two-strike grace period

Removal requires a session to look stale on two consecutive sweeps, which puts real
removal 30–60 seconds behind the process actually exiting. The grace period exists
because the liveness signal is a snapshot: process enumeration can transiently miss a
process (a `cwd` read that fails, a process mid-exec), and a single missed sample should
not delete a live session from every client's view.

`run_sweep` executes four steps in a fixed order, and the order is the mechanism:

1. Compute the stale set for every session currently in the map.
2. `to_remove` = `stale_candidates` ∩ stale set. For each: drop the session from the map,
   drop the candidate entry, broadcast `SessionRemoved`, log at info.
3. Insert every stale ID *not* in `to_remove` into `stale_candidates`.
4. Drop from `stale_candidates` every ID that is not in the stale set — the recovery pass.

Because step 2 reads `stale_candidates` before step 3 writes to it, a session cannot be
added as a candidate and removed within the same sweep; its first strike always costs it
one full interval. Step 4 is what makes the two strikes *consecutive* rather than
cumulative: a session that recovers loses its strike entirely and starts over.

The grace period is therefore counted in sweeps survived, not wall-clock time.
`stale_candidates` stores no timestamps, so a paused or delayed reaper loop stretches the
"~60 seconds" arbitrarily, and there is no way to ask how long a session has been a
candidate.

The whole sweep — enumeration comparison, map mutation, broadcasts, logging — runs while
holding the session mutex. This is the opposite of the state poller's three-phase design,
and it is acceptable only because the sweep does no I/O: `spawn_reaper` calls
`enumerate_claude_processes()` *before* locking, and the sweep itself is pure in-memory
set work.

## Sweep diagnostics

Because the reaper deletes things a user can see, every input to a removal decision is
recoverable from `debug` logs, and the removal itself is `info`:

| Level | Emitted where | Content |
|---|---|---|
| debug | start of `check_session_liveness` | count of distinct process cwds and the cwd set itself |
| debug | per session in `check_session_liveness` | session id, session cwd, `alive` boolean — or a distinct "no CWD, marking stale" line |
| info | per removal in `run_sweep` | session id, "Reaped stale session" |
| debug | end of `run_sweep` | sessions checked, newly added candidates, removals |

The "no claude processes found" case — the single most important diagnostic, since an
empty enumeration means *every* session is a removal candidate — is flagged by the
discovery segment's `enumerate_claude_processes`, which logs the empty case explicitly
and otherwise logs the count and each process's pid and cwd. The reaper's own cwd-set log
covers the same ground from the consumer side.

The summary counts are approximate: `sessions_checked` is read after removals have been
applied, so it under-reports by the number of sessions reaped in that sweep.

## Segment boundaries

- **discovery** owns process enumeration (`enumerate_claude_processes`, `ProcessInfo`,
  child-process dedup) and the enumeration-side logging; the reaper is a consumer that
  takes the process list as a parameter and never reads the process table itself.
- **session-registry** owns the session map, the `stale_candidates` field, and the
  `SessionRemoved` event contract; the reaper's removals are one of that event's
  triggers, alongside `/session-remove`.
- **session-state** owns staleness-to-`idle` for sessions that are still running but
  abandoned (`SESS-020`–`SESS-022`, deferred). The division: the reaper handles *dead
  processes* and deletes; state staleness handles *live-but-abandoned sessions* and
  re-labels. A session being reaped is a statement about the OS, not about the transcript.
- **platform / tmux** owns pane enumeration and validation; the reaper does not consult
  tmux today (see Technical Debt).
- **websocket** owns delivery of the broadcast the reaper emits.

## Decisions & Alternatives

| Decision | Chosen | Alternatives Considered | Rationale |
|----------|--------|------------------------|-----------|
| Liveness join key | Session `cwd` string equality against process cwds | Track the session's PID; match on transcript path | [inferred] `Session` has no PID field and hooks never supply one; cwd is the only value both a registered session and an enumerated process reliably carry. The known false-alive/false-dead cases are the price. |
| Grace before removal | Two consecutive sweeps | Remove on first detection; wall-clock timeout | A single enumeration is a snapshot that can transiently miss a process; deleting a live session from every client's view is worse than ~60 seconds of a dead one lingering. |
| Grace bookkeeping | `HashSet` of candidate IDs, no timestamps | `HashMap<id, first_seen_stale>` | [inferred] The sweep interval is fixed, so "survived one sweep" and "~30 seconds" were treated as the same statement; a set is the smaller structure. |
| Removal ordering within a sweep | Compute removals from the pre-existing candidate set, then insert new candidates | Insert candidates first, then remove all stale candidates | Inserting first would make a session stale-and-removed in one sweep, collapsing the grace period to zero. |
| Recovery handling | Clear candidacy for any session no longer stale | Let strikes accumulate across non-consecutive sweeps | Cumulative strikes would eventually reap a healthy session that had two unrelated bad samples; consecutive strikes only fire on sustained absence. |
| Sweep concurrency | Enumerate processes outside the lock, run the whole sweep inside it | Three-phase collect/check/apply like the state poller | The sweep performs no I/O once it has the process list, so the critical section is bounded in-memory work; the poller's phased design exists to keep file reads out of the lock and has no analogue here. |
| Sweep cadence | Fixed 30 seconds, first sweep 30 seconds after startup | Configurable interval; sweep immediately at startup | [inferred] Reaping is recovery, not a hot path; the initial delay also gives startup discovery time to settle before anything is eligible for deletion. |
| Sessions without a cwd | Treated as stale | Treated as alive (unprovable, so leave alone) | A session that cannot be located cannot be verified against any process, and leaving it means it can never be removed by any mechanism; the grace period bounds the damage. |

## Open Questions & Future Decisions

1. **Should pinning protect a session from reaping?** The registry lets a user pin a
   session, and the reaper ignores the flag entirely (`REAP-012`). Pinning currently
   means "keep this at the top of my view", not "keep this in the map"; if it is meant to
   mean both, the reaper needs a skip and the grace bookkeeping needs to not accumulate
   candidacy for pinned sessions.
2. **Should liveness be PID-based?** Carrying the discovered PID on `Session` would
   eliminate both the same-directory false-alive and the path-spelling false-dead at the
   cost of a new field that hook-registered sessions cannot fill.
3. **Should paths be normalized before comparison?** Canonicalizing both sides (resolving
   symlinks and `/private` prefixes) is the cheap partial fix, but canonicalization is
   itself filesystem I/O and would have to move outside the lock.
4. **Should the sweep interval be configurable?** The 30-second literal is the only tuning
   knob in the module and is not exposed in `settings.toml`.

### Deferred

None. Live-but-abandoned session handling is deliberately not this segment's work; it is
tracked as `SESS-020`–`SESS-022` in session-state.

## Technical Debt & Inconsistencies

- **tmux pane disappearance is not a staleness signal.** The intent is that a tracked
  session whose `tmux_pane` is no longer in `tmux list-panes` becomes a stale candidate;
  the implementation checks cwd only and never consults tmux (`REAP-007`). A session
  whose pane was closed while a sibling process keeps its directory alive is never reaped.
- **Pinned sessions are reaped.** Neither handled nor tested — no test anywhere exercises
  a pinned session against a sweep.
- **`sessions_checked` in the sweep summary is read after removals**, so it under-counts
  by the number of sessions that sweep removed.
- **`newly_stale_candidates` counts loop iterations, not set insertions** — the
  `HashSet::insert` return value is discarded. It happens to be correct only because
  removals are computed first, which makes the counter silently wrong if that ordering is
  ever changed.
- **Candidacy for externally removed sessions is cleaned only incidentally.** When
  `/session-remove` deletes a session that was a stale candidate, the entry survives until
  the next sweep's recovery pass drops it for not being in the stale set — the right
  outcome reached by an unrelated predicate, and a session re-registered under the same ID
  in between inherits a strike it did not earn.
- **The 30-second interval is a bare literal** in `spawn_reaper`, duplicated nowhere and
  configurable nowhere.
- **`spawn_reaper` itself is untested.** Coverage stops at `run_sweep_shared`: the
  integration test drives sweeps by calling it directly, so the interval, the pre-sweep
  sleep, and the enumerate-then-sweep pairing are unexercised.
- **Per-session debug logging is unconditional**, so a fleet of sessions produces a log
  line per session per 30 seconds at debug level.

## Behavioral Quirks

- **Being alive is a property of a directory, not of a process.** Two sessions in one
  repository are indistinguishable to the reaper; kill one and both stay listed.
- **The first sweep happens 30 seconds after startup, not at startup.** `spawn_reaper`
  sleeps before its first iteration, so a daemon restarted after a crash shows dead
  sessions discovered from session files for up to 90 seconds before they clear.
- **A recovered session pays no penalty, and a flapping one is never reaped.** A session
  that alternates stale/alive on successive sweeps has its candidacy cleared every other
  sweep and survives indefinitely.
- **`stale_candidates` is not visible through any endpoint.** There is no way to ask
  whether a session is one strike from deletion; the only signal is the debug log.
- **Removal is silent to the session itself.** Reaping deletes the map entry and
  broadcasts; nothing is written to the transcript and no notification is raised, so a
  client that missed the broadcast sees the session simply vanish from `GET /status`.

## References

- `reaper-specs.md` — this segment's EARS specs (`REAP-*`).
- `docs/intent/discovery/` — process enumeration this segment consumes (`DISC-*`).
- `docs/intent/session-registry/` — the session map, `stale_candidates`, and the
  `SessionRemoved` event (`REG-*`).
- `docs/intent/session-state/` — staleness-to-`idle` for live-but-abandoned sessions
  (`SESS-020`–`SESS-022`).
- `docs/high-level-design.md` — the three mechanisms; the rebuild-don't-persist tenet.
- `src/reaper.rs`, `src/main.rs` (spawn point), `src/models.rs` (`stale_candidates`).
