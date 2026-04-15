## Context

The reaper in `src/reaper.rs` runs every 30 seconds, calling `enumerate_claude_processes()` from `src/process_discovery.rs` to get all running `claude` process CWDs, then comparing against tracked session CWDs. If a session's CWD doesn't match any process CWD on two consecutive sweeps, the session is removed.

From the bug logs, sessions that are actively receiving `/state-update` and `/notify` calls are being reaped ~48 seconds after registration — implying the reaper marks them stale on the first sweep (immediately after the session becomes active) and removes them on the second. This points to `enumerate_claude_processes()` returning an empty list or returning processes with CWDs that don't match the registered session CWD.

On Linux, `sysinfo` reads `/proc/<pid>/cwd` (a symlink). This can silently return nothing if: the process has exited between refresh and read, the CWD symlink resolves differently than expected (e.g. `/proc` path vs resolved path), or `sysinfo` is built without the right feature flags.

## Goals / Non-Goals

**Goals:**
- Add `debug`-level logging at each reaper sweep that shows exactly what process CWDs were found
- Log each session CWD being evaluated and the specific reason it's considered stale
- Log when `enumerate_claude_processes()` returns an empty slice (the most likely smoking gun)
- Make it possible to diagnose the issue by running botsignal with `RUST_LOG=debug`

**Non-Goals:**
- Fixing the underlying bug (unknown until diagnostics reveal the cause)
- Changing reaper behavior or timing
- Adding new configuration options

## Decisions

**Decision: `debug` level, not `info`**
The existing reaper already logs at `info` when it reaps a session. Sweep-level diagnostics are noisy (fire every 30s) and belong at `debug` level so they don't pollute normal operation. Users reproducing the bug run with `RUST_LOG=botsignal=debug`.

**Decision: Log in `check_session_liveness`, not just `run_sweep`**
The stale-detection logic lives in `check_session_liveness`. Logging there (process CWD set, each session CWD comparison) gives the most precise data. `run_sweep` already has the remove/candidate logic and can log the counts.

**Decision: No structural changes**
Keep `check_session_liveness` as a pure function returning a `HashSet`. Add logging inside it without changing the signature or return type. This keeps tests untouched.

## Risks / Trade-offs

- [Risk] Debug logs are verbose at scale (many sessions) → Acceptable: `debug` level is opt-in and the sweep is infrequent (30s)
- [Risk] Logging inside `check_session_liveness` means test output may include log noise → Mitigation: tests don't initialize a logger, so tracing macros are no-ops

## Open Questions

- Does `sysinfo` on Linux require calling `refresh_processes` with specific `UpdateKind` flags to populate `/proc/<pid>/cwd`? The current code uses `UpdateKind::Always` for `cwd` — this should work but is worth confirming in the debug output.
- Is the session `cwd` field set correctly at registration time, or does `/session-add` receive a different path than what the process reports?
