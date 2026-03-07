## Why

There is no unified way to see the state of all Claude Code sessions running on your machine. Users running multiple Claude instances across tmux panes have no central dashboard or API to query session status, receive notifications, or manage sessions. `claudewatch` solves this by providing a CLI daemon with a REST API that aggregates session state from Claude Code hooks.

## What Changes

- Introduce `claudewatch`, a new Rust CLI binary with subcommands:
  - `claudewatch start` — launches an HTTP daemon serving a REST API
  - `claudewatch session-add <tmux_pane>` — CLI command that reads hook JSON from stdin and posts to the daemon's `/session-add` endpoint
  - `claudewatch session-remove` — CLI command that reads hook JSON from stdin and posts to `/session-remove`
- The daemon tracks active Claude sessions in memory, keyed by `session_id`
- On startup, the daemon scans tmux panes to detect already-running Claude instances
- REST endpoints:
  - `POST /session-add` — register a new Claude session
  - `POST /session-remove` — deregister a session
  - `GET /status` — return all active sessions
  - `POST /notify` — receive notification hook payloads from Claude sessions
- Users wire up Claude Code hooks (`SessionStart`, `SessionEnd`, `Notification`) to call the CLI subcommands

## Capabilities

### New Capabilities
- `daemon`: HTTP server lifecycle — startup, shutdown, tmux pane scanning on init
- `session-management`: Adding, removing, and querying Claude sessions via REST API and CLI subcommands
- `notifications`: Receiving and storing notification hook payloads from Claude sessions
- `cli`: CLI subcommand parsing and stdin hook JSON handling

### Modified Capabilities

(none — greenfield project)

## Impact

- New Rust crate with dependencies on axum, tokio, serde, and tmux CLI interaction
- Users must configure Claude Code hooks to point at the `claudewatch` binary
- No breaking changes to any existing systems
