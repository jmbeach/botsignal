## 1. macOS: Add window-on-current-Space visibility check

- [x] 1.1 Add a `has_window_on_current_space(pid: i32) -> bool` function in `src/platform/macos.rs` that uses `CGWindowListCopyWindowInfo(kCGWindowListOptionOnScreenOnly, 0)` via direct FFI, enumerates the returned array, and returns true if any entry's `kCGWindowOwnerPID` matches the given PID. Fail-open: return true if the API returns null.
- [x] 1.2 Update `should_suppress_notification_internal()` to call `has_window_on_current_space(terminal_pid)` after the frontmost PID check — return false (don't suppress) if no terminal window is on the current Space.

## 2. Debug logging

- [x] 2.1 Add `tracing::debug!` in `should_suppress_notification_internal()` logging: frontmost PID, terminal PID, terminal app name, on-current-space result, and final suppress/allow decision. Log at each early-return point so the reason is always visible.

## 3. Tests

- [x] 3.1 Add macOS suppression tests that verify `should_suppress_notification_internal()` returns false when frontmost matches but `has_window_on_current_space` returns false (different Space scenario). Since `has_window_on_current_space` calls a system API, extract the on-current-space check as a parameter or use a test helper to cover the logic.
- [x] 3.2 Verify existing suppression tests still pass with the new parameter/check.
