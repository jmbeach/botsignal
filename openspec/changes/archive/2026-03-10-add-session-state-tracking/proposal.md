## Why

The `/status` endpoint currently returns session metadata (ID, path, cwd, etc.) but provides no insight into what each Claude session is actually doing—whether it's waiting for user input, actively generating, idle, or requesting permission. Adding a current state field enables dashboards, CLI tooling, and automation to show at-a-glance what each session is doing. Claude Code already emits hook events (Stop, Notification) that carry this information—we just need to capture and expose it.

## What Changes

- Add a `current_state` field to the `Session` model representing the session's last-known activity state (e.g., `active`, `waiting_for_user`, `waiting_for_permission`, `idle`, `stopped`)
- Update the `/status` endpoint response to include `current_state` for each session
- Use existing Claude Code hooks (Stop, Notification) to infer and update session state transitions
- Add a new CLI subcommand or extend existing ones to forward state-change signals to the daemon
- Update the `/session-add` endpoint to set initial state on session registration

## Capabilities

### New Capabilities
- `session-state`: Tracking and exposing the current activity state of each Claude Code session, derived from hook events

### Modified Capabilities
- `session-management`: Adding `current_state` field to the Session model and updating session lifecycle endpoints to handle state

## Impact

- **Models**: `Session` struct gains a `current_state` field
- **Routes**: `/status` response includes new field; `/session-add` accepts optional initial state; new or modified endpoint for state updates
- **CLI**: Hook handlers (`notify`, `session-add`) updated to extract and forward state information
- **Hooks**: May need additional hook event handling or new CLI entry point for state updates
- **API consumers**: Non-breaking addition—new field in `/status` response JSON
