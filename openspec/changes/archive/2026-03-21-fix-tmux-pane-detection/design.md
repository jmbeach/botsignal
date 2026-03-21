## Context

The daemon currently has two code paths for detecting Claude sessions in tmux panes at startup:

1. **`scan_tmux_panes()`** — runs `tmux list-panes -a -F "#{pane_id} #{pane_current_command}"` and matches panes where the current command is exactly `"claude"`. This is fast but fragile: the Claude CLI sometimes reports its version string (e.g. `"2.1.76"`) as the process name, causing missed detections.

2. **`discover_sessions()`** — uses `sysinfo` to enumerate actual OS processes named `"claude"`, then correlates them with tmux panes via `build_pane_pid_map()` (parent PID matching). This is robust and already the primary discovery mechanism used for ongoing monitoring.

Both are called during startup in `main.rs` (lines ~79-97). The `scan_tmux_panes()` results are inserted first, then `discover_sessions()` results are merged in. When `scan_tmux_panes()` fails to detect a pane, it creates an inconsistent startup state.

## Goals / Non-Goals

**Goals:**
- Eliminate the unreliable `pane_current_command` matching code path
- Unify session detection at startup to use the single, proven `discover_sessions()` path
- Remove dead code and associated tests cleanly

**Non-Goals:**
- Changing how `discover_sessions()` works internally
- Modifying `build_pane_pid_map()` or the sysinfo-based process enumeration
- Adding new detection heuristics (e.g. fuzzy matching on version strings)
- Changing the `resolve_tmux_context()` helper (it may still be used elsewhere)

## Decisions

### Decision 1: Remove `scan_tmux_panes()` entirely rather than fixing its matching logic

**Rationale:** `discover_sessions()` already provides a superset of the functionality with better reliability. Fixing `scan_tmux_panes()` (e.g. adding fuzzy matching or prefix checks) would maintain a redundant code path that adds complexity without benefit. The process-based approach in `discover_sessions()` is fundamentally more robust because it inspects actual OS process state rather than relying on how tmux reports the running command.

**Alternative considered:** Broaden the match in `scan_tmux_panes()` to check if the command contains "claude" or matches a known pattern. Rejected because it still can't handle all edge cases and duplicates logic already in `discover_sessions()`.

### Decision 2: Keep `resolve_tmux_context()` if used by other code paths

**Rationale:** `resolve_tmux_context()` resolves tmux session name and window name for a pane. It may be called from `discover_sessions_with_processes()` or other paths. Only remove it if `scan_tmux_panes()` is its sole caller.

## Risks / Trade-offs

- **[Slight startup latency increase]** → `discover_sessions()` uses sysinfo process enumeration which may be marginally slower than a simple `tmux list-panes` parse. Mitigation: the difference is negligible for a one-time startup call, and `discover_sessions()` is already called immediately after anyway.
- **[Behavioral change in session ordering]** → Sessions previously detected by `scan_tmux_panes()` were inserted first with `current_state: "active"`. Now all sessions come through `discover_sessions()` which infers state from transcripts. Mitigation: This is actually an improvement — startup state detection from transcripts is more accurate than blanket "active".
