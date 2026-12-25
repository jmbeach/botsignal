---
parent: high-level-design
prefix: REAP
---

# Reaper — EARS Specs

## Sweep loop

- [x] **REAP-001**: When the daemon starts, the system shall spawn a background reaper task that runs stale-session sweeps for the lifetime of the process.
- [x] **REAP-002**: The reaper task shall start one sweep every 30 seconds, sleeping the full interval before its first sweep and after a sweep skipped per REAP-023.
- [x] **REAP-003**: When a reaper sweep begins, the system shall enumerate running Claude processes once and use that single snapshot for every liveness comparison in the sweep.
- [x] **REAP-023**: If the process listing for a reaper sweep failed (DISC-030), then the system shall skip the rest of that sweep, removing no session and leaving every stale-candidate record as it was.
- [x] **REAP-024**: When a reaper sweep decides whether a session has been stale on two consecutive sweeps, the system shall disregard sweeps skipped per REAP-023, so that a session found stale by the last sweep before a skip and by the first sweep after it is removed, unless its stale-candidate record was cleared in between (REG-033).

## Liveness detection

- [x] **REAP-004**: When a reaper sweep evaluates a session that has no `pid` and whose `cwd`, compared per REAP-020, equals the working directory of no Claude process enumerated per DISC-001 to DISC-003, the system shall treat that session as stale for that sweep.
- [x] **REAP-005**: When a reaper sweep evaluates a session that has no `pid` and whose `cwd`, compared per REAP-020, equals the working directory of any Claude process enumerated per DISC-001 to DISC-003, the system shall treat that session as alive for that sweep, including when that process's pid is held by another session.
- [x] **REAP-006**: When a reaper sweep evaluates a session whose `pid` and `cwd` are both null, the system shall treat that session as stale for that sweep.
- [x] **REAP-018**: When a reaper sweep evaluates a session whose `pid` is the pid of a Claude process enumerated per DISC-001 to DISC-003, the system shall treat that session as alive for that sweep, whatever the session's `cwd`.
- [x] **REAP-019**: When a reaper sweep evaluates a session whose `pid` is not the pid of any Claude process enumerated per DISC-001 to DISC-003, the system shall treat that session as stale for that sweep, even when one of those processes has the same working directory.
- [x] **REAP-020**: When a reaper sweep compares a session's `cwd` with a process's working directory, the system shall compare their canonical paths (the filesystem's own path for the directory: symbolic links resolved, letter case as stored on disk, no trailing slash), using a path exactly as recorded when it is relative or cannot be canonicalized.
- [x] **REAP-021**: When a reaper sweep canonicalizes paths, the system shall do so without holding the session-state lock.
- [x] **REAP-022**: The reaper shall leave every session's stored `cwd` unchanged.

## Grace period and removal

- [x] **REAP-008**: When a reaper sweep finds a session stale that was not already a stale candidate, the system shall record it as a stale candidate and shall not remove it in that sweep.
- [x] **REAP-009**: When a reaper sweep finds a session stale that was already a stale candidate, the system shall remove that session from the session map and clear its stale-candidate record.
- [x] **REAP-010**: When a reaper sweep finds a session alive that was recorded as a stale candidate, the system shall clear its stale-candidate record and retain the session, so that removal requires staleness on two consecutive sweeps.
- [x] **REAP-011**: When a reaper sweep removes a session, the system shall broadcast a `SessionRemoved` event carrying that session's id.
- [x] **REAP-012**: The reaper shall not consult a session's `pinned` flag; a pinned session that is stale on two consecutive sweeps shall be removed like any other.

## Logging

- [x] **REAP-013**: When a reaper sweep removes a stale session, the system shall emit an `info`-level log containing that session's id and indicating removal due to stale-process detection.
- [x] **REAP-014**: When a reaper sweep runs and is not skipped per REAP-023, the system shall emit exactly one `debug`-level log, including when no sessions are tracked, containing the number of Claude processes enumerated per DISC-001 to DISC-003, their pids, and their canonical working directories.
- [x] **REAP-015**: When the Claude-process enumeration a reaper sweep consumes succeeds (DISC-030) and returns no processes, the system shall emit a `debug`-level log stating explicitly that no Claude processes were found.
- [x] **REAP-016**: When a reaper sweep evaluates a session's liveness, the system shall emit a `debug`-level log containing that session's id, its `pid`, its `cwd`, which of `pid`, `cwd`, or `none` decided the result, and whether it was found alive or stale.
- [x] **REAP-017**: When a reaper sweep completes without being skipped per REAP-023, the system shall emit a `debug`-level log containing the number of sessions checked, the number newly recorded as stale candidates, and the number removed.
- [x] **REAP-025**: If the process listing for a reaper sweep failed (DISC-030) and it is the reaper's first listing or the one before it succeeded, then the system shall write one message to stderr, regardless of log-level configuration, stating that the process table could not be read and that stale sessions are not being removed.
- [x] **REAP-026**: When the process listing for a reaper sweep succeeds (DISC-030) and the reaper's previous listing failed, the system shall write one message to stderr, regardless of log-level configuration, stating that the process table can be read again and that stale sessions are being removed again.
- [x] **REAP-027**: When a reaper sweep's process listing has the same outcome (DISC-030) as the reaper's previous one, or is its first and succeeds, the system shall write nothing about the listing to stderr.
