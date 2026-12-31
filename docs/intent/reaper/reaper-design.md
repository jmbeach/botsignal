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

It is the last of the HLD's four mechanisms (process/pane discovery) running in its
recovery role: discovery adds what the daemon missed at startup, the reaper subtracts
what has since died.

Implementation is `src/reaper.rs`, spawned from `src/main.rs` immediately after startup
discovery and before the state poller. The module is layered so the decision logic is
testable without a clock, a process table, or a filesystem:

| Function | Role |
|---|---|
| `resolve_cwds(paths) -> HashMap<String, String>` | The only filesystem access: canonicalizes each distinct absolute path; comparisons are on the resulting text, since `Path` equality would ignore a trailing slash on a path that did not resolve |
| `check_session_liveness(&sessions, &[ProcessInfo], &resolved) -> HashSet<String>` | Pure: which session IDs currently look dead |
| `run_sweep(&mut State, &[ProcessInfo], &resolved)` | One sweep against owned state: candidate bookkeeping, removals, broadcasts, logging |
| `run_sweep_shared(&AppState, &[ProcessInfo])` | Collects cwds under the lock, resolves them unlocked, then locks again and calls `run_sweep` |
| `sweep_listing(&AppState, Option<&[ProcessInfo]>)` | Runs `run_sweep_shared` on a listing that succeeded; does nothing with one that failed |
| `listing_report(was_failing, is_failing)` | The stderr line for a change in whether listings fail, or none if nothing changed |
| `spawn_reaper(AppState)` | The 30-second loop: sleep, enumerate processes, report a change in whether that works, hand the listing to `sweep_listing` |

The grace-period bookkeeping lives on `State` as `stale_candidates: HashSet<String>`
(session-registry owns the field). The reaper is its only reader and the only writer that
adds to it; the registry clears a session's entry when the session is registered or removed.

## Liveness: PID first, working directory as fallback

The enumeration a sweep judges against is the final list discovery returns, after it has
skipped processes whose working directory cannot be read and dropped Claude processes
nested under another. A live session whose process is missing from that list for two
sweeps is reaped.

Each session is judged by the strongest evidence it carries:

| Session carries | Alive when |
|---|---|
| a `pid` | that pid is in the sweep's enumeration of Claude processes |
| no `pid`, a `cwd` | some enumerated process has the same canonical working directory |
| neither | never; it is stale |

**A pid is decisive in both directions.** When it is absent from the enumeration the
session is stale even if another Claude process runs in the same directory, which is what
lets one of two sibling sessions be reaped while the other stays. When it is present the
session is alive whatever its `cwd` says, including when `cwd` is null. The pid is looked
up in the enumeration rather than probed on its own, so a pid the OS has recycled for some
unrelated program does not keep a session alive.

**The working directory decides only for sessions with no pid**: those registered by a
client that found no Claude ancestor, and discovered sessions whose process could not be
identified with certainty. Both sides are canonicalized before comparison, because the
same directory has several spellings on macOS: `/tmp` and `/var` are symlinks into
`/private`, and the kernel reports a process's directory in the resolved form whatever
the session recorded. Canonical means the filesystem's own path, so on a case-insensitive
volume two spellings that differ only in letter case also match. A path that cannot be
canonicalized, such as a deleted directory, is compared as written, and so is a relative
one, which would otherwise be resolved against the daemon's directory. The session's stored `cwd` is never rewritten.

The fallback answers "is any Claude process here?", not "is this session's process here?",
so a pid-less session stays listed as long as anything runs in its directory. It errs
toward keeping a dead session rather than deleting a live one.

A session with neither value cannot be tied to any process, and no later sweep could
change that, so it is treated as stale and the grace period bounds its visibility.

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

A strike belongs to one registration, not to a session id. `/session-add` and
`/session-remove` clear it, so a session resumed in a new process is judged afresh. This
matters when a session holding a strike re-registers between a sweep's process
enumeration and its evaluation: the new pid is missing from that sweep's list, and an
inherited strike would delete a live session.

**A failed process listing skips the sweep.** When discovery reports that the process
table could not be read, there is no evidence about any session, so nothing is judged:
no session is removed, no strike is added, and none is cleared. The next sweep comes at
the usual interval. Strikes are consecutive across sweeps that ran, so a session found
stale, then skipped, then found stale again is removed: two real listings agreed.

While listings fail, dead sessions stay listed, so the reaper says so on stderr, where
`RUST_LOG` cannot hide it. It reports a change, not a state: once when listing starts
failing and once when it works again.

The grace period is therefore counted in sweeps survived, not wall-clock time.
`stale_candidates` stores no timestamps, so a paused or delayed reaper loop stretches the
"~60 seconds" arbitrarily, and there is no way to ask how long a session has been a
candidate.

Everything that touches the OS happens outside the session mutex. `spawn_reaper`
enumerates processes before locking; `run_sweep_shared` then holds the lock just long
enough to copy the `cwd` of each pid-less session, releases it to canonicalize, and locks
again for the sweep, which is pure in-memory set work. A session that registers between
the two locks has no resolved path and is compared as written; at worst it earns a first
strike, which the next sweep clears.

## Sweep diagnostics

Because the reaper deletes things a user can see, every input to a removal decision is
recoverable from `debug` logs, and the removal itself is `info`:

| Level | Emitted where | Content |
|---|---|---|
| debug | start of `check_session_liveness`, once per sweep even with no sessions | count of enumerated processes, their pids, and their canonical cwds |
| debug | per session in `check_session_liveness` | session id, pid, cwd, which of them decided (`pid`, `cwd`, or `none`), and the `alive` boolean |
| info | per removal in `run_sweep` | session id, "Reaped stale session" |
| debug | end of `run_sweep` | sessions checked, newly added candidates, removals |

The "no claude processes found" case — the single most important diagnostic, since an
empty enumeration means *every* session is a removal candidate — is flagged by the
discovery segment's `enumerate_claude_processes`, which logs the empty case explicitly
and otherwise logs the count and each process's pid and cwd. The reaper's own snapshot log
covers the same ground from the consumer side. A skipped sweep emits none of the logs
above; its record is discovery's `debug` log of the failed listing, with the stderr reports
marking where a run of failures starts and ends.

The summary counts are approximate: `sessions_checked` is read after removals have been
applied, so it under-reports by the number of sessions reaped in that sweep.

## Segment boundaries

- **discovery** owns process enumeration (`enumerate_claude_processes`, `ProcessInfo`,
  child-process dedup) and the enumeration-side logging; the reaper is a consumer that
  takes the process list as a parameter and never reads the process table itself.
- **session-registry** owns the session map, the `stale_candidates` field, and the
  `SessionRemoved` event contract; the reaper's removals are one of that event's
  triggers, alongside `/session-remove` and a new session replacing an ended one on its
  pane.
- **session-state** owns what a live session is doing, read from its pane or, without
  one, its transcript. The division: the reaper handles *dead processes* and deletes;
  session-state labels live ones. A session being reaped is a statement about the OS,
  not about the pane or the transcript.
- **platform / tmux** owns pane enumeration and validation; the reaper does not consult
  tmux (see Decisions & Alternatives).
- **event-stream** owns delivery of the broadcast the reaper emits.

## Relies on

- A sweep runs only on a listing that discovery reports as read (`discovery` § When the
  process table cannot be read, DISC-030, DISC-031). Pinned by
  `failed_listings_remove_nothing_and_leave_strikes_alone` in `tests/reaper_tests.rs`.
- A session's pid is compared against the pids discovery enumerates, so both must name the
  same process of a nested pair (`discovery` § Process identity, DISC-003, DISC-026).
  Pinned by `a_hook_registered_session_lives_exactly_as_long_as_its_claude_process` in
  `tests/claude_ancestor_tests.rs`.
- The pid and cwd a sweep judges are read from the session record (`session-registry`
  § The `Session` record, REG-001, REG-032). Pinned by the same test.
- A strike counts against a single registration because the registry clears it when a
  session is registered or removed (`session-registry` § Registration: `POST /session-add`,
  § Deregistration: `POST /session-remove`, REG-033, REG-034). Pinned by
  `session_resumed_during_a_sweep_is_not_reaped_on_its_old_strike` in
  `tests/reaper_integration_tests.rs`.
- Removing a session leaves a pane it owned without an owner (`session-state`
  § Choosing a session's state source, *One session per pane*, SESS-030). Pinned by
  `a_reaped_owner_leaves_the_pane_without_one` in `tests/pane_state_source_tests.rs`.

## Decisions & Alternatives

| Decision | Chosen | Alternatives Considered | Rationale |
|----------|--------|------------------------|-----------|
| Liveness join key | The session's pid, with canonical `cwd` for sessions that have none | Canonical `cwd` for every session; pid only | A directory cannot distinguish two sessions running in it, so cwd alone keeps a dead session listed beside a live sibling. Pid alone would reap every session whose process could not be identified. |
| Recycled pids | Look the pid up among running Claude processes | Also store and compare process start time | A recycled pid misleads the sweep only if the new owner is itself a Claude process, which is rare enough not to justify a second field on every session. |
| Pid-less session beside identified ones | Any process in the directory keeps it alive | Ignore processes already claimed by another session's pid | Excluding claimed processes would catch more dead sessions but turns any mistaken claim into deletion of a live one. |
| Closed tmux panes | Not a staleness signal | Treat a session whose `tmux_pane` is missing from `tmux list-panes` as stale | Closing a pane normally ends the Claude process in it, which the pid check sees; a process that outlives its pane is still a live session. The pane listing is also empty when tmux itself fails, so trusting it would make every tmux session a removal candidate. |
| Grace before removal | Two consecutive sweeps | Remove on first detection; wall-clock timeout | A single enumeration is a snapshot that can transiently miss a process; deleting a live session from every client's view is worse than ~60 seconds of a dead one lingering. |
| Failed process listing | Skip the sweep and leave strikes as they are | Clear all strikes; retry at once; treat it as an empty listing | An empty listing makes every session stale, so two failures in a row would empty the session map. Clearing strikes would discard evidence from a listing that worked. A retry adds a second path for something the next sweep covers 30 seconds later. |
| Reporting failed listings | On stderr, when they start and when they stop | A log line; a line for every failure | `RUST_LOG` can discard a log line, and dead sessions would then stay listed with no explanation. A table that stays unreadable would repeat the same line every 30 seconds. |
| Grace bookkeeping | `HashSet` of candidate IDs, no timestamps | `HashMap<id, first_seen_stale>` | [inferred] The sweep interval is fixed, so "survived one sweep" and "~30 seconds" were treated as the same statement; a set is the smaller structure. |
| Removal ordering within a sweep | Compute removals from the pre-existing candidate set, then insert new candidates | Insert candidates first, then remove all stale candidates | Inserting first would make a session stale-and-removed in one sweep, collapsing the grace period to zero. |
| Recovery handling | Clear candidacy for any session no longer stale | Let strikes accumulate across non-consecutive sweeps | Cumulative strikes would eventually reap a healthy session that had two unrelated bad samples; consecutive strikes only fire on sustained absence. |
| Sweep concurrency | Enumerate and canonicalize outside the lock, run the whole sweep inside it | Canonicalize inside the lock; canonicalize `cwd` once at registration | Path resolution is filesystem I/O and can stall on a slow volume, which would block every hook request. Resolving at registration would either change the `cwd` clients see or need a second stored path. |
| Sweep cadence | Fixed 30 seconds, first sweep 30 seconds after startup | Configurable interval; sweep immediately at startup | [inferred] Reaping is recovery, not a hot path; the initial delay also gives startup discovery time to settle before anything is eligible for deletion. |
| Sessions with neither pid nor cwd | Treated as stale | Treated as alive (unprovable, so leave alone) | Such a session can never be verified against any process, and leaving it means no mechanism would ever remove it; the grace period bounds the damage. |

## Open Questions & Future Decisions

1. **Should pinning protect a session from reaping?** The registry lets a user pin a
   session, and the reaper ignores the flag entirely (`REAP-012`). Pinning currently
   means "keep this at the top of my view", not "keep this in the map"; if it is meant to
   mean both, the reaper needs a skip and the grace bookkeeping needs to not accumulate
   candidacy for pinned sessions.
2. **Should the sweep interval be configurable?** The 30-second literal is the only tuning
   knob in the module and is not exposed in `settings.toml`.

### Deferred

None. What a live session is doing is deliberately not this segment's work; session-state
owns it.

## Technical Debt & Inconsistencies

- **Pinned sessions are reaped.** Neither handled nor tested — no test anywhere exercises
  a pinned session against a sweep.
- **`sessions_checked` in the sweep summary is read after removals**, so it under-counts
  by the number of sessions that sweep removed.
- **`newly_stale_candidates` counts loop iterations, not set insertions** — the
  `HashSet::insert` return value is discarded. It happens to be correct only because
  removals are computed first, which makes the counter silently wrong if that ordering is
  ever changed.
- **The 30-second interval is a bare literal** in `spawn_reaper`, duplicated nowhere and
  configurable nowhere.
- **`spawn_reaper` itself is untested.** Coverage stops at `sweep_listing` and
  `run_sweep_shared`: the tests drive sweeps by calling them directly, so the interval, the pre-sweep
  sleep, the enumerate-then-sweep pairing, and the writing of a listing report to stderr are
  unexercised.
- **Per-session debug logging is unconditional**, so a fleet of sessions produces a log
  line per session per 30 seconds at debug level.

## Behavioral Quirks

- **Nothing is reaped while the process table stays unreadable.** Dead sessions remain
  listed until a listing succeeds.
- **Without a pid, being alive is a property of a directory.** Two pid-less sessions in one
  repository are indistinguishable to the reaper; kill one and both stay listed.
- **Sessions that shared one process share its fate.** `/clear` starts a new session id in
  the same Claude process. If the old session's `SessionEnd` never arrives, both ids carry
  the same live pid, so the reaper keeps both. In tmux the registry removes the old one when
  the new one registers on its pane; outside tmux it stays listed until that process exits.
- **Resuming a session in a new process needs the hook.** Discovery runs only at startup, so
  without a `SessionStart` hook a resumed session still carries its former pid and is
  reaped even though the new process runs in the same directory.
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
  A notification the session had pending is dismissed, since every removal goes through
  the registry's one removal method (`session-registry` § Replacing the session a pane
  held before).

## References

- `reaper-specs.md` — this segment's EARS specs (`REAP-*`).
- `docs/intent/discovery/` — process enumeration this segment consumes (`DISC-*`).
- `docs/intent/session-registry/` — the session map, `stale_candidates`, and the
  `SessionRemoved` event (`REG-*`).
- `docs/intent/session-state/` — the state of live sessions (`SESS-*`).
- `docs/high-level-design.md` — the four mechanisms; the rebuild-don't-persist tenet.
- `src/reaper.rs`, `src/main.rs` (spawn point), `src/models.rs` (`stale_candidates`).
