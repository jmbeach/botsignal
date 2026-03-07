## Context

Users running multiple Claude Code sessions in tmux have no way to see all sessions at once or receive centralized notifications. Each session is isolated in its own pane. Claude Code supports hooks (SessionStart, SessionEnd, Notification) that can call external commands, providing the integration point for a monitoring daemon.

This is a greenfield Rust project with no existing codebase.

## Goals / Non-Goals

**Goals:**
- Provide a long-running daemon (`claudewatch start`) that tracks Claude sessions via a REST API
- Provide CLI subcommands that translate Claude Code hook events into API calls to the daemon
- On startup, auto-detect existing Claude sessions by scanning tmux panes
- Keep the architecture simple — in-memory state, single-process, no database

**Non-Goals:**
- Persistent storage of session history across daemon restarts
- Web UI or TUI dashboard (API only for now)
- Multi-machine / networked session aggregation
- Authentication or access control on the API (localhost-only)

## Decisions

### HTTP framework: axum
**Rationale:** axum is the most widely adopted async Rust HTTP framework, built on tokio and hyper. It has excellent ergonomics for JSON APIs, strong ecosystem support, and is actively maintained. Alternatives considered: actix-web (heavier, actor model unnecessary), warp (less intuitive filter chaining).

### In-memory state with Arc<Mutex<T>>
**Rationale:** Session data is small (tens of entries at most) and ephemeral. A simple `Arc<Mutex<HashMap<String, Session>>>` shared across handlers is sufficient. No need for a database, persistent file, or even a concurrent map like dashmap. If the daemon restarts, it rescans tmux panes to recover state.

### CLI uses reqwest to talk to daemon
**Rationale:** CLI subcommands (`session-add`, `session-remove`) read hook JSON from stdin, then POST it to the running daemon. Using reqwest (blocking client) keeps the CLI subcommands simple and fast. The daemon address defaults to `http://127.0.0.1:3456` (configurable via `CLAUDEWATCH_PORT` env var).

### tmux scanning via `tmux list-panes`
**Rationale:** On startup, the daemon runs `tmux list-panes -a -F "#{pane_id} #{pane_current_command}"` and filters for panes running `claude`. This gives immediate state recovery without requiring hooks to have fired. If tmux is not running, scanning is skipped gracefully.

### Stdin-based hook input
**Rationale:** Claude Code hooks pipe JSON to stdin of the command. The CLI binary reads stdin, parses it as the hook payload, and forwards the relevant fields to the daemon. The tmux pane ID is passed as a CLI argument (`$TMUX_PANE`).

## Risks / Trade-offs

- **[Data loss on restart]** → Mitigated by tmux pane scanning on startup; sessions are re-detected automatically. Notification history is lost, but that's acceptable for v1.
- **[Port conflict]** → Mitigated by making the port configurable via `CLAUDEWATCH_PORT`. Default 3456 is unlikely to conflict.
- **[tmux not available]** → Mitigated by gracefully skipping the scan. Users without tmux can still use the hook-based flow.
- **[Stale sessions]** → If a Claude session crashes without firing SessionEnd, the session remains in state. Future work could add periodic tmux rescanning to prune stale entries.
