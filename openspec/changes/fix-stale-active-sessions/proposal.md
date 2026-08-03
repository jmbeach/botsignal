## Why

Sessions that end with a user message as the last meaningful JSONL entry (e.g., the user typed something but Claude never responded, or the process died mid-turn) are inferred as "active" and stay that way forever. The state poller skips re-inference when the transcript file's mtime hasn't changed, and `infer_session_state()` has no concept of time — it only looks at the entry type, not how old it is. This means a session whose last activity was hours ago still shows as "Active" in the UI.

## What Changes

- Add timestamp-based staleness detection to `infer_session_state()`: if the last JSONL entry's `timestamp` field is older than a configurable threshold, return `idle` instead of `active`
- Update the state poller to periodically re-evaluate sessions even when the transcript file's mtime hasn't changed, so stale sessions can be detected
- Add a configuration option for the staleness threshold (default: 5 minutes)

## Capabilities

### New Capabilities
- `stale-session-detection`: Detect and mark sessions as idle when their last transcript entry is older than a configurable time threshold

### Modified Capabilities
- `session-state`: Add staleness-based idle inference — sessions inferred as "active" from transcript content must also pass a freshness check based on the entry's timestamp

## Impact

- `src/process_discovery.rs` — `infer_session_state()` gains timestamp awareness
- `src/state_poller.rs` — Must re-evaluate sessions periodically even without mtime changes
- Configuration/CLI args — New staleness threshold parameter
