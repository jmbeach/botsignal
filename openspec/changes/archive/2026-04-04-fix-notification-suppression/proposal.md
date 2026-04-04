## Why

Notifications are being incorrectly suppressed when the user is on a different desktop/Space or when a different application is focused. The suppression logic should only suppress when the user is actively looking at the relevant terminal window, but the current `frontmostApplication()` (macOS) and `xdotool getactivewindow` (Linux) checks appear to report the terminal as frontmost in situations where it isn't — leading to missed notifications across desktops and when other apps are in focus.

## What Changes

- Add diagnostic logging to the suppression decision path to capture the actual values returned by `frontmostApplication()` / `xdotool` and the terminal PID, so the root cause can be identified and verified
- On macOS, add a desktop/Space visibility check so that a terminal on a different Space is never considered "frontmost" for suppression purposes (the Accessibility API can report whether a window is on the current Space)
- On Linux, verify the `xdotool getactivewindow` check correctly accounts for different workspaces/virtual desktops and fix if not
- Add integration tests covering cross-desktop and cross-app suppression scenarios

## Capabilities

### New Capabilities

### Modified Capabilities
- `focused-pane-suppression`: Add desktop/Space awareness to the "terminal is frontmost" check — suppression must require the terminal window to be visible on the user's current desktop, not just that the terminal process is frontmost

## Impact

- `src/platform/macos.rs` — `should_suppress_notification_internal()`, `frontmost_pid()`, possibly new Space/visibility helper
- `src/platform/linux.rs` — `should_suppress_notification()`, `is_terminal_frontmost()`
- Existing suppression tests will need updating to cover cross-desktop scenarios
- No API or dependency changes expected
