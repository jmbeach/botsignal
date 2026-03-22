## 1. Tmux Focus Query

- [x] 1.1 Add `is_pane_focused(pane_id: &str, runner: &dyn CommandRunner) -> bool` to `src/tmux.rs` that runs `tmux display-message -p -t <pane_id> "#{session_attached} #{window_active} #{pane_active}"` and returns `true` only when all three are `1`. Returns `false` on any failure (fail-open).

## 2. NativeAppActivator Trait Extension

- [x] 2.1 Add `fn window_count(&self, pid: i32) -> usize` to the `NativeAppActivator` trait. Real impl queries `kAXWindowsAttribute` array length (reuse pattern from `ax_get_app_and_window`). Returns `0` on failure.
- [x] 2.2 Add `window_count` to `MockNativeAppActivator` (return `1`), `NoopNativeAppActivator` (return `0`)

## 3. Suppression Logic

- [x] 3.1 Add `should_suppress_notification(tmux_pane: Option<&str>, terminal_app: &str, runner: &dyn CommandRunner, activator: &dyn NativeAppActivator) -> bool` that combines the focus checks: for tmux sessions, checks `is_pane_focused()` + terminal frontmost; for non-tmux sessions, checks terminal frontmost + `window_count() == 1`
- [x] 3.2 Call `should_suppress_notification()` in `POST /notify` handler after dedup but before `notifier.send()`. If suppressed, skip send but continue with state updates and return `200 OK`. Log suppression at info level.
- [x] 3.3 Call `should_suppress_notification()` in the notification poller's `@CONTENTCLICKED` handler before `activate_terminal()` + `focus_tmux_pane()`. If already focused, skip both. Fail-open: if check fails, do the focus actions.

## 4. Tests

- [x] 4.1 Unit test `is_pane_focused` with mock CommandRunner: "1 1 1" → true, "1 0 1" → false, "0 1 1" → false, command failure → false
- [x] 4.2 Unit test `window_count` real impl with mock AX (or test the mock/noop return values)
- [x] 4.3 Unit test `should_suppress_notification` for all scenarios: tmux pane focused + terminal frontmost (suppress), tmux pane focused + terminal not frontmost (send), tmux pane not focused (send), no tmux pane + frontmost + 1 window (suppress), no tmux pane + frontmost + multiple windows (send), no tmux pane + not frontmost (send)
- [x] 4.4 Integration test for `POST /notify` verifying state transitions still occur when notification is suppressed (mock notifier should NOT receive `send()` call, but session state should update and pending list should be deduped)
