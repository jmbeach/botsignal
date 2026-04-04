## Context

Botsignal tracks active Claude CLI sessions by matching their CWD against running `claude` processes discovered via the `sysinfo` crate. Every 30 seconds, the reaper sweeps all tracked sessions and marks any whose CWD doesn't match a running process as stale candidates; on the second consecutive detection, the session is removed.

On Linux, `sysinfo`'s `Process::cwd()` returns `None` when the calling process lacks permission to read `/proc/<pid>/cwd` (requires same UID or `CAP_SYS_PTRACE`). The current code uses `filter_map` with `p.cwd()?`, silently dropping these processes entirely. The reaper then sees zero matching processes and reaps all sessions.

On macOS, `cwd()` works reliably via `proc_pidinfo`, so this bug is macOS-invisible.

## Goals / Non-Goals

**Goals:**
- Claude processes with unreadable CWDs are still enumerated (not silently dropped)
- Each platform owns its CWD resolution: Linux uses `/proc/<pid>/cwd` readlink, macOS uses sysinfo
- Maintain existing behavior on macOS where CWD is always available

**Non-Goals:**
- Changing the 30-second sweep interval or grace period logic
- Adding PID tracking to sessions (would require model changes across the API surface)
- Supporting non-Linux, non-macOS platforms (e.g., Windows/FreeBSD)
- Changing how session discovery works (only fixing liveness detection)

## Decisions

### 1. Make `ProcessInfo.cwd` optional rather than dropping processes

**Decision:** Change `cwd: String` to `cwd: Option<String>` in `ProcessInfo`.

**Rationale:** The current `filter_map` approach silently discards processes when CWD is unavailable, which is the root cause of the bug. Making CWD optional preserves the process in the list and lets downstream code (reaper, discovery) decide how to handle the missing data.

**Alternative considered:** Keep `cwd: String` and use a sentinel value like `"<unknown>"`. Rejected because it's error-prone (sentinel could accidentally match a real path or be forgotten in comparisons).

### 2. Add `resolve_process_cwd` to the `Platform` trait as the sole CWD source

**Decision:** Add a `fn resolve_process_cwd(&self, pid: u32) -> Option<String>` method to the `Platform` trait. This is the **only** mechanism for resolving process CWDs — `sysinfo`'s `.with_cwd()` is removed from `enumerate_claude_processes` entirely.

- **Linux (`LinuxPlatform`):** Uses `std::fs::read_link(format!("/proc/{}/cwd", pid))`.
- **macOS (`MacPlatform`):** Uses `sysinfo` internally to query the process CWD via `proc_pidinfo` — the same mechanism used today, just moved from `enumerate_claude_processes` into the platform.
- **NoopPlatform:** Returns `None`.

**Rationale:** Using one code path per platform (instead of sysinfo-first-then-fallback) is simpler and avoids the bug where sysinfo silently fails on Linux. Each platform owns its CWD resolution strategy entirely. This follows the existing pattern where the `Platform` trait is the extension point for OS-specific behavior.

**Alternative considered:** Keeping sysinfo as the primary source with a platform fallback chain. Rejected because it adds unnecessary complexity — if sysinfo doesn't work reliably on Linux, there's no reason to try it first.

### 3. No special-case reaper behavior for unknown CWDs

**Decision:** Processes with `cwd: None` are included in the process list but simply don't match any session's CWD. The existing reaper logic works as-is — a session is stale if no process CWD matches it, and unknown CWDs match nothing.

**Rationale:** The grace period already provides a buffer against transient failures. Unknown-CWD processes don't need special treatment — they just can't vouch for any session. This keeps the reaper logic unchanged beyond handling `Option<String>` in the CWD comparison.

## Risks / Trade-offs

- **[Risk] `ProcessInfo.cwd` type change breaks callers** → All code that accesses `ProcessInfo.cwd` must be updated. Mitigation: the compiler will catch all sites; the change is mechanical.

- **[Risk] Unknown CWD processes can't protect their sessions** → If Linux readlink fails for a process, its session will be reaped after the grace period even though the process is alive. Mitigation: readlink should work for same-user processes; a warning log surfaces the issue.
