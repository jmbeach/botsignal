## Why

On Linux, `sysinfo`'s `Process::cwd()` frequently returns `None` because reading `/proc/<pid>/cwd` requires either the same UID or `CAP_SYS_PTRACE`. When CWD is unavailable, `enumerate_claude_processes()` silently drops the process via `filter_map`, making the reaper think the session's process has exited. After two sweeps (~60s), the session is incorrectly reaped even though the Claude process is still alive. This needs to be fixed now because it makes botsignal unusable on Linux.

## What Changes

- Make `ProcessInfo.cwd` optional (`Option<String>`) so processes with unreadable CWDs are still enumerated
- Add `resolve_process_cwd(pid)` to the `Platform` trait as the sole CWD source — Linux uses `/proc/<pid>/cwd` readlink, macOS uses sysinfo
- Remove sysinfo `.with_cwd()` from process enumeration entirely
- Update the reaper's `check_session_liveness` to treat processes with unknown CWDs as alive (conservative: don't reap if we can't confirm the process is gone)

## Capabilities

### New Capabilities

- `cross-platform-process-cwd`: Reliable CWD resolution for claude processes across macOS and Linux, with platform-specific fallbacks when sysinfo fails

### Modified Capabilities

- `stale-session-cleanup`: Sessions must not be reaped when their backing process is alive but CWD is unreadable; liveness detection must use process existence as a fallback when CWD matching is unavailable

## Impact

- `src/process_discovery.rs`: `ProcessInfo` struct change (`cwd: String` → `cwd: Option<String>`), `enumerate_claude_processes()` no longer drops processes with unknown CWDs
- `src/reaper.rs`: `check_session_liveness()` logic updated to handle `None` CWDs on processes
- `tests/reaper_tests.rs` and `tests/reaper_integration_tests.rs`: Tests updated for new `ProcessInfo` shape and new liveness edge cases
- No new dependencies; uses existing `sysinfo` crate plus `std::fs::read_link` on Linux
