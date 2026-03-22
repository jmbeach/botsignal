## Why

`scan_tmux_panes()` detects Claude sessions by matching `pane_current_command == "claude"` exactly, but the Claude CLI sometimes reports its version string (e.g. `"2.1.76"`) as the process name. This causes tmux panes running Claude to go undetected at daemon startup, leading to missed sessions until the periodic `discover_sessions()` picks them up later.

## What Changes

- **Remove `scan_tmux_panes()` entirely** from `src/tmux.rs` and its call site in `src/main.rs` startup flow.
- **Rely solely on `discover_sessions()`** for initial session detection at startup. This function already uses `sysinfo` process inspection + `build_pane_pid_map()` to robustly correlate Claude processes with tmux panes via parent PID matching, independent of how the CLI reports its process name.
- **Remove associated tests** for `scan_tmux_panes()` in `tests/daemon_tests.rs`.

## Capabilities

### New Capabilities

_(none — this is a removal of a redundant code path)_

### Modified Capabilities

- `terminal-detection`: The tmux pane detection requirement changes — panes are no longer detected via `pane_current_command` string matching; detection is unified through process-based discovery.

## Impact

- `src/tmux.rs`: Remove `scan_tmux_panes()` function and its helper `resolve_tmux_context()` (if solely used by it).
- `src/main.rs`: Remove the initial `scan_tmux_panes()` call in the startup sequence; `discover_sessions()` becomes the single entry point for session detection.
- `tests/daemon_tests.rs`: Remove tests for `scan_tmux_panes` parsing logic.
- No API or dependency changes. `build_pane_pid_map()` remains intact as it's used by `discover_sessions()`.
