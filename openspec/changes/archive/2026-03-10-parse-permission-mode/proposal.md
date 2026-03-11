## Why

Permission mode is always null for sessions discovered via process discovery (startup scanning). The transcript `.jsonl` files already contain `permissionMode` on `user`-type entries, but claudewatch never reads transcript file contents — it only uses file metadata (path, modification time). This means the `/status` endpoint always reports `permission_mode: null` for auto-discovered sessions, reducing visibility into how each Claude session is configured.

## What Changes

- Parse the transcript `.jsonl` file during process discovery to extract the most recent `permissionMode` value from `user`-type entries
- Populate `Session.permission_mode` with the parsed value instead of hardcoding `None`
- The permission mode can change mid-session (e.g., user switches from `default` to `acceptEdits`), so we should read the last `user` entry's `permissionMode`

## Capabilities

### New Capabilities

- `transcript-parsing`: Reading and extracting fields from Claude Code transcript `.jsonl` files

### Modified Capabilities

- `session-management`: Sessions discovered via process discovery will now include `permission_mode` populated from transcript file content

## Impact

- **Code**: `src/process_discovery.rs` — add transcript file reading logic
- **Code**: Possibly a new module or utility for JSONL parsing
- **Dependencies**: `serde_json` already available for JSON parsing
- **Performance**: Reading transcript files adds I/O during startup discovery; should read efficiently (e.g., read last few lines rather than entire file)
