## Context

Claudewatch tracks Claude Code sessions in an in-memory HashMap. Sessions are added via `POST /session-add` (triggered by Claude Code hooks) and removed via `POST /session-remove`. If the terminal is force-quit or the process crashes, the remove hook never fires, leaving stale sessions in state indefinitely. The daemon already uses `sysinfo` for process discovery at startup, so liveness-checking infrastructure exists.

## Goals / Non-Goals

**Goals:**
- Detect and remove sessions whose backing Claude process is no longer running
- Run automatically in the background without user intervention
- Reuse existing process discovery infrastructure (`sysinfo` crate, `enumerate_claude_processes`)

**Non-Goals:**
- Persisting sessions across daemon restarts (startup discovery already handles this)
- Detecting network-disconnected remote sessions
- Adding a manual "cleanup" CLI command or API endpoint (can be added later)

## Decisions

### 1. Background tokio task with periodic sweep

**Decision**: Spawn a `tokio::spawn` task in the daemon startup that runs a sweep every 30 seconds.

**Rationale**: The daemon already runs on tokio. A simple interval-based task is lightweight, easy to test, and doesn't require additional dependencies. 30 seconds balances responsiveness with CPU cost — `sysinfo` process enumeration is cheap but shouldn't run too frequently.

**Alternatives considered**:
- *File-system watcher on transcript files*: More complex, platform-specific, and transcript files may persist after process death.
- *OS-level process exit notifications (kqueue/kevent)*: Would require storing PIDs at session-add time and more complex platform code. More responsive but harder to implement and test.

### 2. Liveness check via `sysinfo` process enumeration

**Decision**: On each sweep, call `enumerate_claude_processes()` to get all running `claude` PIDs with their CWDs. For each tracked session, check if there's still a matching claude process. A session is "stale" if no running claude process matches it.

**Matching strategy**:
- For tmux sessions (session_id starts with `tmux-`): Check if the tmux pane still exists and has a running claude process via `tmux list-panes`
- For hook-registered sessions: Match by `cwd` — if no running claude process has a CWD matching the session's CWD, the session is stale
- For sessions with a `transcript_path`: As a secondary signal, check if the transcript file's mtime is recent (within last 5 minutes). A session with both no matching process AND a stale transcript is definitely dead.

**Rationale**: Reuses `enumerate_claude_processes()` which already exists in `process_discovery.rs`. CWD matching is the same approach used at startup discovery. This avoids needing to add PID tracking to the Session model.

**Alternatives considered**:
- *Store PID in Session and check with `kill(pid, 0)`*: Simpler per-check but requires modifying Session struct, HookPayload, and all session creation paths. PIDs can also be reused by the OS.
- *Check transcript file lock*: Claude doesn't hold file locks on transcripts.

### 3. Graceful removal with logging

**Decision**: When a stale session is detected, remove it from state and log at `info` level with the session_id and reason.

**Rationale**: Matches the existing logging pattern (routes.rs logs session-add/remove at info level). No notification is sent to the user — stale session cleanup is a background maintenance operation.

## Risks / Trade-offs

- **[False positive removal]** → A session could be briefly between processes (e.g., Claude restarting). Mitigation: require the session to be detected as stale on two consecutive sweeps before removal (60-second grace period).
- **[CWD matching imprecision]** → Multiple Claude sessions could share the same CWD directory. Mitigation: only remove if *no* claude process matches, not if the specific process is gone. This is conservative — a session is only reaped when the CWD has zero claude processes.
- **[Performance on many sessions]** → `enumerate_claude_processes` scans all system processes. Mitigation: this is already done at startup and is fast (<10ms typically). Running every 30s is negligible overhead.
