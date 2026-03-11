## Why

After the Stop hook sets a session's state to `idle`, there is no mechanism to transition it back to `active` when the user sends a new message and Claude begins processing. This means the `/status` endpoint shows sessions as `idle` while Claude is actively working, which is misleading for dashboards and automation.

## What Changes

- Add a new CLI subcommand `claudewatch state-active` that reads the hook payload from stdin and POSTs to `/state-update` to set the session state to `active`
- Document the new `UserPromptSubmit` hook configuration that calls this subcommand
- Update hook setup docs to include the new hook event

## Capabilities

### New Capabilities
None — this is a thin CLI wrapper around the existing `/state-update` endpoint.

### Modified Capabilities
- `session-state`: Adding the idle→active transition triggered by UserPromptSubmit hook
- `cli`: Adding the `state-active` subcommand

## Impact

- **CLI**: New `state-active` subcommand in `main.rs`
- **Hooks**: New `UserPromptSubmit` hook configuration in docs
- **State machine**: Completes the idle→active cycle; no API changes needed (reuses `/state-update`)
