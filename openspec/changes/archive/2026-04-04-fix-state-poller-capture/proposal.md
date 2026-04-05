## Why

When a user interrupts a Claude Code session, the transcript records a user-type entry with content `[Request interrupted by user]`. The `infer_session_state` function sees this as a regular user message and returns `"active"` — but the session is actually idle (waiting at the prompt). This causes interrupted sessions to permanently display as "Active" in the UI.

## What Changes

- Update `infer_session_state` in `process_discovery.rs` to recognize `[Request interrupted by user]` entries and infer the session as `idle` instead of `active`
- Add array-format content extraction in the user-message branch — the interrupt entry uses `content: [{"type": "text", "text": "..."}]`, not a plain string, so the existing `.as_str()` path cannot see it

## Capabilities

### New Capabilities

_(none)_

### Modified Capabilities

- `session-state`: The state inference logic must treat interrupted sessions as idle

## Impact

- **Code**: `process_discovery.rs` (`infer_session_state` function)
- **Behavior**: Interrupted sessions will correctly show as "idle" instead of "active". No API or WebSocket contract changes.
