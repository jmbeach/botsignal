## Why

When the user is actively looking at the terminal pane where Claude is running, desktop notifications are redundant and distracting. Currently, claudewatch sends a notification for every hook event (stop, question, etc.) regardless of whether the user is already focused on that exact pane. The notification should be suppressed when the user can already see the output.

## What Changes

- Query tmux for full pane focus state (session attached + window active + pane active) using a single `tmux display-message` call
- Compare the notification's source pane focus state against the frontmost terminal app (the daemon already captures the frontmost app PID via `frontmost_pid()` in the notification poller and navigate route)
- Skip sending the desktop notification when the user is already focused on the pane that triggered it
- For non-tmux sessions, suppress when terminal is frontmost and has only one window (via new `window_count()` on `NativeAppActivator` trait)
- Skip redundant `activate_terminal()` + `focus_tmux_pane()` in the notification poller when the user clicks a notification but is already on the correct pane
- Still update session state and dedup pending notifications even when the desktop notification is suppressed
- No CLI changes — the pane ID is already passed in the `NotifyRequest`

## Capabilities

### New Capabilities
- `focused-pane-suppression`: Suppress desktop notifications when the source tmux pane is fully focused in a frontmost terminal, and skip redundant focus actions in the notification poller

### Modified Capabilities
- `notifications`: Add a pre-send check that skips the desktop notification (but not state updates or dedup) when the source pane is focused

## Impact

- **Code**: `src/routes.rs` (notify handler), `src/tmux.rs` (pane focus query), `src/models.rs` (poller click handler)
- **Trait change**: `NativeAppActivator` gains `window_count()` method — all implementors (Real, Mock, Noop) must be updated
- **External commands**: One new `tmux display-message` call per notification
- **Behavior change**: Fewer notifications when user is actively watching — no notifications are lost since the user already sees the output
