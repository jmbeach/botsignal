## Why

The current polling loop in `state_poller.rs` only detects state changes by checking transcript file mtime — it trusts that the in-memory cached state is correct unless the file changes. This means if internal state drifts from reality (e.g., a session's cached fields like `cwd`, `branch`, `terminal_app`, or `current_state` become stale without a transcript update), the system silently serves incorrect data. There is no mechanism to detect and correct these discrepancies, and WebSocket clients are never notified of the correction.

## What Changes

- Add a reconciliation phase to the polling loop that compares cached session state against actual state derived from running processes and transcript files
- Detect discrepancies in key session fields (`current_state`, `cwd`, `branch`, `terminal_app`, `tmux_pane`) between cached and actual values
- Update internal state when discrepancies are found
- Broadcast `SessionUpdated` WebSocket events when reconciliation changes session data, so connected clients stay in sync

## Capabilities

### New Capabilities
- `state-reconciliation`: Periodic comparison of cached session state against actual system state (running processes, transcript files), with automatic correction and notification on discrepancy

### Modified Capabilities
- `session-state`: Requirements change — session state must now be validated against actual system state during each poll cycle, not just when transcript mtime changes
- `state-change-broadcast`: Requirements change — broadcasts must now also be emitted when reconciliation corrects a stale cached value, not only on transcript-driven state changes

## Impact

- `src/state_poller.rs` — Main changes: new reconciliation phase added to poll loop
- `src/process_discovery.rs` — May need new helpers to extract actual state from running processes
- `src/models.rs` — Possible additions for reconciliation diff types
- WebSocket clients will receive additional `SessionUpdated` events when reconciliation corrects drift
- Slight increase in per-poll-cycle work due to process enumeration, but bounded by session count
