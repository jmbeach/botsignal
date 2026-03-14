## Context

Claudewatch already implements session-to-terminal navigation via the notification click handler in `NotificationPoller`. When a user clicks a macOS notification, the system calls `activate_terminal()` and `focus_tmux_pane()` to bring the correct tmux pane into focus. However, this navigation is only triggered by notification clicks — there is no way to invoke it programmatically.

The existing focus logic lives in `src/tmux.rs` (`focus_tmux_pane`, `activate_terminal`) and is called from the `NotificationPoller` in `src/models.rs`. These functions are well-tested and handle edge cases (pane validation, app activation fallback).

## Goals / Non-Goals

**Goals:**
- Expose a `POST /navigate` endpoint that navigates the user to a specific session's terminal/pane
- Add a `navigate` CLI subcommand that calls this endpoint
- Reuse existing `focus_tmux_pane()` and `activate_terminal()` functions

**Non-Goals:**
- Supporting non-tmux terminal navigation (same limitation as existing click-to-focus)
- Adding navigation history or tracking
- Changing the existing notification click behavior

## Decisions

### 1. Endpoint design: `POST /navigate` with `session_id` body

The endpoint accepts a JSON body with `session_id`. It looks up the session, extracts the tmux pane and terminal app, then executes the same focus sequence as the notification click handler.

**Why POST over GET**: This triggers a side effect (focusing a terminal window), so POST is semantically correct. Consistent with other mutation endpoints (`/notify`, `/session-add`).

**Alternative considered**: Using a path parameter (`POST /navigate/:session_id`). Rejected for consistency with other endpoints that use JSON bodies.

### 2. Reuse existing focus functions directly

The handler will call `activate_terminal()` and `focus_tmux_pane()` from `tmux.rs` directly, the same functions used by the notification click handler.

**Why**: These functions are already tested, handle edge cases (pane ID validation, app name validation, fallback activation), and represent the canonical way to navigate to a session.

**Alternative considered**: Extracting a shared "navigate" helper that both the notification poller and the new endpoint call. Rejected as unnecessary indirection — the two call sites have different contexts (async handler vs polling thread) and the functions are simple enough to call directly.

### 3. CLI subcommand mirrors existing patterns

The `navigate` subcommand follows the same pattern as `notify` and `state-active`: it sends an authenticated HTTP request to the running daemon.

### 4. Return 404 for unknown sessions, 422 for sessions without tmux pane

If the session doesn't exist, return 404. If the session exists but has no tmux pane (non-tmux session), return 422 Unprocessable Entity with an error message, since navigation requires a tmux pane.

## Risks / Trade-offs

- **[Race condition]** Session could be removed between lookup and focus execution → Mitigation: Focus functions already handle missing panes gracefully (tmux commands fail silently). Return success even if pane no longer exists, as this is best-effort.
- **[No-op for non-tmux sessions]** Sessions without a tmux pane cannot be navigated to → Mitigation: Return 422 with clear error message so callers understand why.
- **[Lock contention]** Handler needs state lock to look up session → Mitigation: Clone session data and drop lock before executing tmux/terminal commands (same pattern as notification handler).
