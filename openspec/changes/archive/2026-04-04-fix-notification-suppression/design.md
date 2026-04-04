## Context

The notification suppression logic in `should_suppress_notification_internal()` (macOS) determines whether the user is already looking at the relevant terminal pane. It uses `NSWorkspace.frontmostApplication()` to decide if the terminal is "frontmost."

**Confirmed root cause:** When a user switches to a different macOS Space without clicking on another app window, `frontmostApplication()` continues to report the terminal (Ghostty) as the frontmost app. Combined with tmux's `session_attached`/`window_active`/`pane_active` all being 1 (tmux is Space-unaware), the suppression check incorrectly returns true.

Debug logging confirmed this: `frontmost=Some(44446) terminal_pid=44446 is_frontmost=true` even when on a different Space.

**Current suppression flow:**
1. Get frontmost app PID → compare to terminal PID
2. If terminal is frontmost: check tmux pane focus or window count
3. If all checks pass → suppress

The problem is step 1: `frontmostApplication()` is process-level, not Space-aware.

## Goals / Non-Goals

**Goals:**
- Fix suppression so notifications are never suppressed when the terminal is on a different macOS Space
- Add debug-level logging of the suppression decision inputs for future diagnosis
- Maintain existing correct suppression behavior when the terminal IS focused on the current Space

**Non-Goals:**
- Changing the tmux pane focus logic (already correctly checks session_attached, window_active, pane_active)
- Linux changes (bug not reproduced on Linux; `xdotool getactivewindow` is workspace-aware)
- Adding new suppression heuristics beyond the current design
- Supporting Stage Manager or fullscreen edge cases (user confirmed they don't use these)

## Decisions

### 1. macOS: Add window-on-current-Space check via CGWindowListCopyWindowInfo

**Decision:** After confirming the terminal process is frontmost, additionally verify that at least one of its windows is visible on the current Space using `CGWindowListCopyWindowInfo(kCGWindowListOptionOnScreenOnly, ...)`. Enumerate returned window dictionaries and check if any have `kCGWindowOwnerPID` matching the terminal PID. If none match, the terminal is on a different Space — don't suppress.

**Rationale:** `frontmostApplication()` tracks the process-level key application, which persists after switching Spaces if no other app takes focus. `CGWindowListCopyWindowInfo` with `kCGWindowListOptionOnScreenOnly` only returns windows visible on the current Space.

**Alternative considered:** Using `NSScreen` or Accessibility API window position checks — these don't reliably distinguish between Spaces.

### 2. Add debug logging to suppression decision path

**Decision:** Add `tracing::debug!` calls in `should_suppress_notification_internal()` that log the frontmost PID, terminal PID, on-screen status, and final decision.

**Rationale:** The current code only logs at info level when suppression occurs. Debug logging of the inputs will make future diagnosis straightforward.

### 3. Use direct CoreGraphics FFI (no new crate dependency)

**Decision:** Call `CGWindowListCopyWindowInfo` via direct `#[link(name = "CoreGraphics")]` FFI, consistent with the existing CoreGraphics usage in `click_window_titlebar()`.

**Rationale:** The codebase already uses direct FFI for `CGEventCreateMouseEvent` etc. Adding the `core-graphics` crate for one function is unnecessary.

### 4. Fail-open on API errors

**Decision:** If `CGWindowListCopyWindowInfo` returns null, treat as "window is on current Space" (don't suppress → send notification). This is the safe default.

## Risks / Trade-offs

- **[Risk] CGWindowListCopyWindowInfo may have a performance cost** → Mitigation: Called at most once per notification (low frequency), and the API is fast.
- **[Risk] `kCGWindowListOptionOnScreenOnly` behavior with fullscreen apps or Stage Manager** → Mitigation: User confirmed they don't use these. Can revisit if needed later.
