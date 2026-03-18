## Why

The `/status` endpoint and WebSocket responses return session data but lack important context about where each session is running. Users need to see the git branch, tmux session name, and tmux window name for each Claude session to quickly identify and differentiate sessions — especially when running multiple sessions across different projects or branches.

## What Changes

- Add `branch` field to the `Session` struct to track the git branch of each session's working directory
- Add `tmux_session_name` and `tmux_window_name` fields to the `Session` struct
- Populate tmux context (session name and window name) from the existing `TmuxContext` resolver when a session has a `tmux_pane`
- Populate git branch by running `git rev-parse --abbrev-ref HEAD` in the session's `cwd`
- These fields are automatically included in `/status` responses and WebSocket events since `Session` is serialized directly

## Capabilities

### New Capabilities
- `session-context-enrichment`: Enriching Session objects with branch name, tmux session name, and tmux window name at discovery and creation time

### Modified Capabilities
- `session-management`: Session struct gains three new optional fields (`branch`, `tmux_session_name`, `tmux_window_name`) returned in all API responses

## Impact

- **Models**: `Session` struct in `src/models.rs` gains three new `Option<String>` fields
- **Process discovery**: `src/process_discovery.rs` session creation must populate git branch
- **Tmux**: `src/tmux.rs` session creation (scan_tmux_panes) must resolve and store tmux context
- **Routes**: No changes needed — fields are automatically serialized via `Session`
- **API**: `/status` and `/ws` responses will include new fields (additive, non-breaking)
