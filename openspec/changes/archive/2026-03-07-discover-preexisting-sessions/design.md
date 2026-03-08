## Context

Claudewatch is a daemon that tracks running Claude Code sessions. Currently it discovers sessions in two ways:
1. **Hooks**: Claude Code lifecycle hooks (`session-add`, `session-remove`, `notify`) POST to the daemon's HTTP API.
2. **tmux scan**: On startup, the daemon scans tmux panes for processes named `claude` and creates placeholder sessions (with synthetic IDs like `tmux-%42`).

The tmux scan has a significant gap: it can find Claude panes but cannot recover the real session ID, transcript path, or working directory. More importantly, if the user isn't using tmux (or started Claude in a non-tmux terminal before the daemon), those sessions are invisible.

Claude Code stores session data in `~/.claude/projects/`, with a `sessions-index.json` per project directory and JSONL session files. Running Claude processes have a CWD that maps to a project directory. This gives us enough information to correlate processes with sessions.

## Goals / Non-Goals

**Goals:**
- Discover Claude processes that were started before the daemon, recovering their real session IDs and metadata.
- Produce the same `Session` struct used by hook-based registration, so discovered sessions integrate seamlessly.
- Be additive — hook-based and tmux-based discovery continue to work unchanged.

**Non-Goals:**
- Continuous polling/watching for new processes after startup. Hooks handle ongoing registration.
- Supporting non-macOS platforms (sysinfo is cross-platform, but the project currently targets macOS only).
- Resolving tmux pane IDs for process-discovered sessions. These sessions may not be in tmux.

## Decisions

### Decision 1: Use `sysinfo` crate for process enumeration
**Choice**: Add the `sysinfo` crate to enumerate running processes.
**Rationale**: `sysinfo` provides cross-platform process listing with PID, CWD, start time, and command name. It avoids shelling out to `ps` and handles edge cases (zombie processes, permission issues) internally.
**Alternative considered**: Parsing `ps aux` output — fragile, platform-specific, and harder to extract structured data like start time.

### Decision 2: Two-strategy path matching (direct + encoded fallback)
**Choice**: First try direct path comparison between process CWD and `project_path` from `sessions-index.json`. If no match, fall back to encoding the CWD (replacing `/` and `_` with `-`) and comparing against the project directory name.
**Rationale**: `sessions-index.json` contains the authoritative `project_path`, so direct match is preferred. The encoded fallback handles cases where `sessions-index.json` is missing or doesn't contain a `project_path` field.

### Decision 3: Temporal filtering with 5-second buffer
**Choice**: Only consider a session as matching a process if the session file was modified after the process started, minus a 5-second buffer.
**Rationale**: Without temporal filtering, a new Claude instance in the same directory could be matched to a stale session from a previous run. The 5-second buffer accounts for clock skew between process start time and initial session file write.

### Decision 4: Newest-process-first deduplication
**Choice**: Sort discovered processes newest-first. Each session ID can only be claimed by one process (tracked via a `HashSet`). The newest process wins.
**Rationale**: If two Claude processes run in the same directory, the most recently started one is more likely to correspond to the most recently modified session. This produces a strict one-to-one PID-to-session mapping.

### Decision 5: New module `src/process_discovery.rs`
**Choice**: Place all discovery logic in a dedicated module rather than extending `tmux.rs`.
**Rationale**: Process discovery is conceptually distinct from tmux scanning. It reads the filesystem (`~/.claude/projects/`) and uses `sysinfo`, which has no relation to tmux. Keeping it separate follows single-responsibility and makes testing straightforward.

## Risks / Trade-offs

- **[Stale sessions]** → Mitigated by temporal filtering. A session file from days ago won't match a process started minutes ago.
- **[Permission errors reading ~/.claude]** → The daemon runs as the same user who owns `~/.claude`, so this should not occur. If it does, log a warning and skip.
- **[Performance on startup]** → `sysinfo` process enumeration and directory scanning are both fast (sub-second). This runs once at startup, not in a hot path.
- **[Multiple Claude instances in same directory]** → Newest-first deduplication handles this, but the older process won't get matched. This is an acceptable trade-off since hooks will register it when it next triggers a lifecycle event.
- **[Race condition: session file not yet written]** → If a Claude process just started and hasn't written its session file yet, it won't be discovered. The hook will handle it when the session starts its lifecycle.
