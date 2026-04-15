## Why

On Linux, the reaper is incorrectly marking sessions as stale and removing them even when their corresponding `claude` process is still alive. The root cause is unknown — the reaper relies on `enumerate_claude_processes()` finding a process CWD that matches the session CWD, so either process enumeration is failing silently, or the CWD comparison isn't matching as expected on Linux.

## What Changes

- Add detailed `debug`-level logging in `reaper.rs` and `process_discovery.rs` to expose what the reaper sees at sweep time: which processes were found, their CWDs, which sessions are being evaluated, and why each is considered stale.
- Log the full set of discovered process CWDs at each sweep so we can compare against tracked session CWDs.
- Log each session's CWD and the comparison result that leads to it being flagged as stale.
- Add a log line when `enumerate_claude_processes()` returns an empty list (a likely culprit on Linux).

## Capabilities

### New Capabilities

_(none — this is a diagnostic instrumentation change, no new user-visible capabilities)_

### Modified Capabilities

- `stale-session-cleanup`: Add diagnostic logging requirements to the reaper sweep so operators can trace reaping decisions.

## Impact

- `src/reaper.rs`: add debug logging in `check_session_liveness` and `run_sweep`
- `src/process_discovery.rs`: add debug logging in `enumerate_claude_processes`
- No behavior changes; purely additive logging
