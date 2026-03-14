## Why

Users currently can only navigate to a Claude session by clicking a macOS notification. There's no programmatic way to trigger this navigation — for example, from a UI dashboard, CLI command, or automation. Exposing a dedicated endpoint enables any client to focus a specific session on demand, without waiting for or depending on a notification.

## What Changes

- Add a new `POST /navigate` endpoint (requiring Bearer token authentication) that accepts a `session_id` and navigates the user to that session's tmux pane and terminal app
- Reuse existing `focus_tmux_pane()` and `activate_terminal()` functions from the notification click handler
- Add a new `navigate` CLI subcommand so users can trigger navigation from the command line

## Capabilities

### New Capabilities
- `session-navigate`: API endpoint and CLI command to programmatically navigate the user to a target Claude session (activate terminal app and focus tmux pane)

### Modified Capabilities

_(none — this adds a new capability without changing existing behavior)_

## Impact

- **API**: New `POST /navigate` route added to the authenticated router
- **CLI**: New `navigate` subcommand added to the CLI
- **Code**: `src/routes.rs` (new handler), `src/lib.rs` (new route), `src/main.rs` (new subcommand)
- **Dependencies**: None — reuses existing tmux and terminal activation logic
