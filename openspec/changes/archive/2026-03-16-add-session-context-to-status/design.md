## Context

The `/status` endpoint and WebSocket events return `Session` objects that include `session_id`, `tmux_pane`, `cwd`, `current_state`, and `last_lines`. However, users running multiple Claude sessions need more context to quickly identify sessions — specifically which git branch a session is working on and which tmux session/window it belongs to.

The codebase already has `TmuxContext` resolution (`tmux.rs:resolve_tmux_context`) that can get session_name and window_name from a pane ID. Git branch resolution needs to be added.

## Goals / Non-Goals

**Goals:**
- Add `branch`, `tmux_session_name`, and `tmux_window_name` fields to Session
- Populate tmux context at session creation/discovery time using existing `resolve_tmux_context`
- Populate git branch at session creation/discovery time by running `git rev-parse` in the session's cwd
- All new fields appear automatically in `/status` and WebSocket responses (no route changes needed)

**Non-Goals:**
- Tracking branch changes over time (branch is captured at session creation only)
- Refreshing tmux context if a session moves between windows
- Supporting non-git version control systems

## Decisions

### 1. Store tmux context on Session struct rather than resolving at request time
**Rationale:** Tmux context is stable for a session's lifetime — a process doesn't move between panes. Resolving at creation/discovery time avoids repeated `tmux` subprocess calls on every `/status` request. The existing `resolve_tmux_context` function handles all edge cases (invalid pane ID, tmux unavailable).

**Alternative considered:** Lazy resolution on `/status` — rejected because it adds latency to every status request and tmux context doesn't change.

### 2. Resolve git branch via `git rev-parse --abbrev-ref HEAD` in session's cwd
**Rationale:** Standard, reliable way to get the current branch. Runs once at session creation. Sessions without a `cwd` or in non-git directories simply get `None`.

**Alternative considered:** Reading `.git/HEAD` file directly — rejected because `git rev-parse` handles edge cases like worktrees and detached HEAD.

### 3. Populate context in both discovery paths (process_discovery and session-add)
**Rationale:** Sessions enter the system through two paths: startup process discovery and the `POST /session-add` hook. Both paths need enrichment so all sessions have consistent context regardless of how they were discovered.

### 4. Add a `resolve_git_branch` helper in a new or existing module
**Rationale:** Keep git resolution isolated. Place it alongside process discovery since that's where cwd-based session metadata is resolved. The function takes a path and returns `Option<String>`.

## Risks / Trade-offs

- **[Risk] `git rev-parse` subprocess call at session creation** → Low impact: runs once per session, not per request. If git is not installed or cwd is not a repo, returns None gracefully.
- **[Risk] Stale branch info** → The branch field captures the branch at session creation time. If the user switches branches, the stored value becomes stale. This is acceptable for the initial implementation — branch changes are rare during an active Claude session.
- **[Trade-off] Three new Option fields on Session** → Slightly larger serialized payloads, but all are small strings. The serde `skip_serializing_if = "Option::is_none"` pattern can keep payloads clean when values are absent.
