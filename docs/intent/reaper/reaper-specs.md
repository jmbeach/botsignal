---
parent: high-level-design
prefix: REAP
---

# Reaper — EARS Specs

## Sweep loop

- [x] **REAP-001**: When the daemon starts, the system shall spawn a background reaper task that runs stale-session sweeps for the lifetime of the process.
- [x] **REAP-002**: The reaper task shall run one sweep every 30 seconds, sleeping the full interval before its first sweep.
- [x] **REAP-003**: When a reaper sweep begins, the system shall enumerate running Claude processes once and use that single snapshot for every liveness comparison in the sweep.

## Liveness detection

- [x] **REAP-004**: When a reaper sweep evaluates a session whose `cwd` is not string-equal to the `cwd` of any enumerated Claude process, the system shall treat that session as stale for that sweep.
- [x] **REAP-005**: When a reaper sweep evaluates a session whose `cwd` is string-equal to the `cwd` of an enumerated Claude process, the system shall treat that session as alive for that sweep.
- [x] **REAP-006**: When a reaper sweep evaluates a session whose `cwd` is null, the system shall treat that session as stale for that sweep.
- [ ] **REAP-007**: When a reaper sweep evaluates a session carrying a `tmux_pane` that is no longer present in `tmux list-panes`, the system shall treat that session as stale for that sweep.

## Grace period and removal

- [x] **REAP-008**: When a reaper sweep finds a session stale that was not already a stale candidate, the system shall record it as a stale candidate and shall not remove it in that sweep.
- [x] **REAP-009**: When a reaper sweep finds a session stale that was already a stale candidate, the system shall remove that session from the session map and clear its stale-candidate record.
- [x] **REAP-010**: When a reaper sweep finds a session alive that was recorded as a stale candidate, the system shall clear its stale-candidate record and retain the session, so that removal requires staleness on two consecutive sweeps.
- [x] **REAP-011**: When a reaper sweep removes a session, the system shall broadcast a `SessionRemoved` event carrying that session's id.
- [x] **REAP-012**: The reaper shall not consult a session's `pinned` flag; a pinned session that is stale on two consecutive sweeps shall be removed like any other.

## Logging

- [x] **REAP-013**: When a reaper sweep removes a stale session, the system shall emit an `info`-level log containing that session's id and indicating removal due to stale-process detection.
- [x] **REAP-014**: When a reaper sweep compares sessions against process working directories, the system shall emit a `debug`-level log containing the count of distinct process working directories and the directories themselves.
- [x] **REAP-015**: When the Claude-process enumeration a reaper sweep consumes returns no processes, the system shall emit a `debug`-level log stating explicitly that no Claude processes were found.
- [x] **REAP-016**: When a reaper sweep evaluates a session's liveness, the system shall emit a `debug`-level log containing that session's id, its `cwd`, and whether it was found alive or flagged stale.
- [x] **REAP-017**: When a reaper sweep completes, the system shall emit a `debug`-level log containing the number of sessions checked, the number newly recorded as stale candidates, and the number removed.
