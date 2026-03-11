## Why

Sessions are stored in-memory and only removed via explicit `session-remove` API calls triggered by Claude Code hooks. If a user force-quits a terminal, kills a process, or the terminal crashes, the hook never fires and the session becomes stale — persisting indefinitely in the daemon's state. This leads to phantom sessions that clutter the UI and could cause incorrect notification routing.

## What Changes

- Add a background task that periodically checks whether tracked sessions are still alive by verifying their underlying process exists
- Automatically remove sessions whose process is no longer running
- Log cleanup actions for observability

## Capabilities

### New Capabilities
- `stale-session-cleanup`: Background reaper that detects and removes sessions whose backing process has terminated

### Modified Capabilities
- `session-management`: Sessions can now be removed automatically (not just via explicit API call)

## Impact

- `src/daemon.rs` or equivalent: Spawn a new background task alongside the existing notification poller
- `src/models.rs`: May need to store process identifiers (PID) with sessions to enable liveness checks
- `src/routes.rs`: `session-add` may need to capture PID from hook payload
- Process discovery utilities: Reuse existing logic for checking process liveness
