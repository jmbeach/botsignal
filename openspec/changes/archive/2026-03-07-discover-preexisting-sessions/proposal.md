## Why

The daemon currently relies solely on hooks to learn about Claude sessions. If a Claude instance was started before the daemon, it will never be registered. The existing tmux scan only finds pane IDs but cannot recover the real Claude session ID, transcript path, or working directory. We need a process-level discovery mechanism that correlates running Claude processes with their session files to populate the daemon's state at startup.

## What Changes

- Add a startup scan that discovers running Claude processes via the `sysinfo` crate, extracting PID, CWD, and start time.
- Enumerate `~/.claude/projects/` for JSONL session files and `sessions-index.json` to map project paths to session IDs.
- Match processes to sessions by comparing process CWD against project paths (direct match and encoded-path fallback).
- Apply a temporal constraint: a session only matches if it was modified after the process started (with a 5-second buffer).
- Deduplicate matches so each session ID is claimed by at most one process (newest process wins).
- Merge discovered sessions into the daemon state at startup alongside the existing tmux scan.

## Capabilities

### New Capabilities
- `process-discovery`: Discover running Claude processes and correlate them with session files to recover full session metadata (session_id, cwd, transcript_path) for pre-existing instances at daemon startup.

### Modified Capabilities
- `daemon`: The startup sequence gains an additional scan step (process discovery) that runs alongside or after the tmux pane scan.
- `session-management`: Sessions discovered via process scanning are added to the session store with the same data model as hook-registered sessions.

## Impact

- **Dependencies**: Adds the `sysinfo` crate to `Cargo.toml`.
- **Code**: New module `src/process_discovery.rs`; changes to `src/main.rs` startup logic to call the new scanner.
- **Filesystem reads**: Reads `~/.claude/projects/` directory tree and `sessions-index.json` files at startup.
- **Existing behavior**: No breaking changes. Hook-based registration continues to work. tmux scan continues to run. Process discovery is additive.
