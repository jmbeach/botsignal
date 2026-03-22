## Context

Claudewatch sends macOS desktop notifications when Claude stops, asks a question, or needs permission. The notify flow is: CLI hook → `POST /notify` → daemon sends notification via `alerter_rs`. The daemon already tracks which tmux pane each session belongs to (`tmux_pane` field on Session) and has `frontmost_pid()` for detecting the active application. The `NativeAppActivator` trait already provides `find_app()` to resolve a terminal app name to its PID.

Currently, notifications fire unconditionally. When the user is already staring at the pane where Claude is running, the notification is noise.

## Goals / Non-Goals

**Goals:**
- Suppress desktop notifications when the source tmux pane is fully focused (session attached, window active, pane active) AND the terminal app is frontmost
- Suppress desktop notifications for non-tmux sessions when the terminal is frontmost and has only one window
- Preserve all session state transitions (idle, waiting_for_user, etc.) even when the notification is suppressed
- Skip redundant focus actions in the notification poller when the user clicks a notification but is already on the correct pane

**Non-Goals:**
- Handling multiple terminal windows attached to different tmux sessions — accepted edge case assuming one terminal with one attached session at a time
- Adding a user-configurable toggle for this behavior — it should always be on
- Handling non-macOS platforms

## Decisions

### Decision 1: Check focus on the daemon side, no CLI changes

**Choice**: Perform the "is this pane focused?" check in the daemon's notify route handler. The CLI already passes `tmux_pane` in the `NotifyRequest`, so no CLI changes are needed.

**Rationale**: The daemon already has `frontmost_pid()`, `NativeAppActivator`, and `CommandRunner` for tmux calls. The CLI is a thin HTTP client and should stay that way.

**Alternative considered**: CLI-side check with a `--skip-if-focused` flag. Rejected because it duplicates logic.

### Decision 2: Single `tmux display-message` call for three focus flags

**Choice**: Use `tmux display-message -p -t <pane_id> "#{session_attached} #{window_active} #{pane_active}"` to get all three flags in one subprocess call. All three must be `1` to consider the pane focused. Fail-open: if the command fails, don't suppress.

**Rationale**: Checking only `#{pane_active}` is insufficient — a pane can be "active" in its window while the window is not the current window, or the session is detached. All three levels (session, window, pane) must be confirmed. One tmux call is efficient and the codebase already shells out to tmux in `resolve_tmux_context()` and `focus_tmux_pane()`.

**Alternative considered**: Separate `tmux list-panes` + `tmux display-message` calls. Rejected — one call is simpler and faster.

### Decision 3: Combine pane focus + terminal frontmost as the suppression condition

**Choice**: Only suppress when BOTH conditions are true: (1) the tmux pane is fully focused (attached + window active + pane active), and (2) the terminal application is the frontmost macOS app (via `frontmost_pid()` compared to `NativeAppActivator::find_app()`).

**Rationale**: If the terminal is in the background, the user needs the notification even if the pane happens to be "active" in tmux. Both conditions are necessary.

### Decision 4: Non-tmux sessions — suppress only with single terminal window

**Choice**: When a session has no `tmux_pane`, suppress the notification only if the terminal app is frontmost AND has exactly one window (queried via AX `kAXWindowsAttribute` array length). If multiple windows exist, send the notification since we can't determine which window has the Claude session.

**Rationale**: With multiple terminal windows, frontmost tells us the app is active but not which window the user is looking at. Single window removes the ambiguity.

### Decision 5: Add `window_count()` to `NativeAppActivator` trait

**Choice**: Add `fn window_count(&self, pid: i32) -> usize` to the `NativeAppActivator` trait. Real impl queries `kAXWindowsAttribute` (pattern already exists in `ax_get_app_and_window`). Mock returns 1, Noop returns 0.

**Rationale**: Keeps the AX API usage behind the existing mockable trait for testability. Consistent with `find_app()`, `raise_window()`, `click_titlebar()`.

### Decision 6: Two suppression points — send path and poller click path

**Choice**: Apply the focus check in two places:
1. `POST /notify` handler: skip `notifier.send()` when pane is focused
2. Notification poller `@CONTENTCLICKED` handler: skip `activate_terminal()` + `focus_tmux_pane()` when already on the correct pane

**Rationale**: The poller's click path runs `activate_terminal` (AX APIs + `open -a` + title bar click) and `focus_tmux_pane` (3 tmux calls). These are wasted when the user is already on the right pane. Same check, same fail-open behavior.

### Decision 7: Still dedup when suppressing

**Choice**: Always dismiss existing pending notifications for the session (dedup step) even when the new notification is suppressed. No new entry is added to the pending list since nothing was sent.

**Rationale**: Stale notification banners should be cleared regardless. The dedup → check focus → skip send flow ensures clean state.

## Risks / Trade-offs

- **[Race condition]** The user could switch away between the check and the notification send. → Mitigation: Best-effort optimization. The race window is sub-100ms. A missed notification is low-impact.
- **[tmux command latency]** One extra tmux subprocess call per notification. → Mitigation: tmux commands are <10ms. Notifications are infrequent.
- **[Multiple terminals edge case]** If the user has multiple terminal windows attached to different tmux sessions, frontmost PID can't distinguish which window. → Mitigation: Accepted. We assume one terminal with one attached session at a time.
- **[False suppression with multiple monitors]** Terminal could be "frontmost" on one monitor while the user looks at another. → Mitigation: macOS `frontmostApplication` reflects keyboard focus, a reasonable proxy.
