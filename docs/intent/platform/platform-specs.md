---
parent: high-level-design
prefix: PLAT
---

# Platform — EARS Specs

## Platform abstraction and selection

- [x] **PLAT-001**: The system shall route all OS-specific behavior — desktop notifications, terminal activation, pane focus, and focus detection — through a `Platform` trait exposing `check_prerequisites`, `send_notification`, `run_poll_loop`, `navigate_to_pane`, and `should_suppress_notification`, with no OS-specific code outside the platform implementations.
- [x] **PLAT-002**: The `Platform` trait shall be object-safe and `Send + Sync + 'static` so the daemon can hold it as `Arc<dyn Platform>`.
- [x] **PLAT-003**: When the crate is compiled for macOS the system shall bind `DefaultPlatform` to `MacPlatform`, when compiled for Linux to `LinuxPlatform`, and on any other target to `NoopPlatform`.
- [x] **PLAT-004**: Each `Platform` implementation shall hold its own internal working state (pending notification queues, D-Bus notification ids, action channels, command runners), and `State` shall hold only `sessions`, `stale_candidates`, `terminal_app`, `platform`, `tmux_resolver`, and `broadcast_tx`.
- [x] **PLAT-005**: `NoopPlatform` shall be compiled on every target, unguarded by `cfg`, and shall implement `check_prerequisites`, `send_notification`, and `run_poll_loop` as no-ops, `navigate_to_pane` as `Ok(())`, and `should_suppress_notification` as `false` so that it never suppresses a notification.
- [x] **PLAT-006**: When the daemon constructs `State`, it shall spawn a dedicated OS thread running the selected platform's `run_poll_loop`.
- [x] **PLAT-007**: If a platform prerequisite is missing at daemon startup, then the system shall emit a warning and shall continue starting the daemon.
- [x] **PLAT-008**: The system shall gate the macOS-only crates (`alerter_rs`, `objc2`, `objc2-foundation`, `objc2-app-kit`, `accessibility-sys`, `core-foundation`) under `[target.'cfg(target_os = "macos")'.dependencies]` and the Linux-only crate `notify-rust` under `[target.'cfg(target_os = "linux")'.dependencies]`, so that neither set is compiled for the other target.
- [x] **PLAT-009**: When a notification backend requires an icon, the system shall write the bundled logo to `<cache_dir>/botsignal/logo.png` if it is not already present and reference it by path, and shall send the notification without an icon if that write fails.
- [ ] **PLAT-010**: When the daemon starts on a target where `DefaultPlatform` is `NoopPlatform`, the system shall warn that desktop notifications and click-to-focus are unavailable on this platform.

## macOS — notification dispatch

- [x] **PLAT-MAC-001**: When `send_notification` is called on `MacPlatform`, the system shall first dismiss any live notification for that session via `Alerter::remove(session_id)` and remove that session's entries from its pending queue.
- [x] **PLAT-MAC-002**: When `send_notification` is called on `MacPlatform`, the system shall send via `alerter_rs` with the notification grouped by `session_id`, the title as title, the message as body, the subtitle as a distinct subtitle field when present, and the on-disk icon path.
- [x] **PLAT-MAC-003**: When `send_notification` is called on `MacPlatform` with a `sound` value other than `"none"`, the system shall pass that value to `alerter_rs` as the notification sound; when the value is `"none"` or absent, it shall send no sound.
- [x] **PLAT-MAC-004**: When `MacPlatform` sends a notification successfully, the system shall retain its handle in the pending queue, dropping the oldest entry first whenever the queue has reached 100 entries.
- [x] **PLAT-MAC-005**: If sending a notification on `MacPlatform` fails, then the system shall report the failure on stderr and shall add no pending entry.

## macOS — click-to-focus poll loop

- [x] **PLAT-MAC-006**: On each iteration of `MacPlatform::run_poll_loop`, the system shall read the frontmost application PID before calling `try_wait()` on any pending notification handle.
- [x] **PLAT-MAC-007**: When a pending macOS notification handle reports completion, the system shall treat it as a focus request only when its activation type is `@CONTENTCLICKED`, and shall discard it without focusing for any other activation type.
- [x] **PLAT-MAC-008**: When `MacPlatform::run_poll_loop` handles a focus request, the system shall re-evaluate suppression using the PID snapshotted for that iteration and shall perform no terminal activation or pane focus when the result is to suppress.
- [x] **PLAT-MAC-009**: When `MacPlatform::run_poll_loop` handles an unsuppressed focus request, the system shall activate the terminal application and then focus the notification's tmux pane.
- [x] **PLAT-MAC-010**: While `MacPlatform::run_poll_loop` has pending notification handles outstanding, the system shall sleep 100 ms between iterations; otherwise it shall sleep 500 ms.
- [ ] **PLAT-MAC-011**: If `try_wait()` on a pending macOS notification handle returns an error, then the system shall retain the pending entry rather than discarding it, so that a transient error does not lose the user's click.

## macOS — terminal activation

- [x] **PLAT-MAC-012**: When `MacPlatform` activates a terminal application, the system shall reject an app name that is empty or begins with `-` before passing it to `open -a`.
- [x] **PLAT-MAC-013**: When `MacPlatform` activates a terminal application whose PID is running, the system shall raise its window via the Accessibility API and then run `open -a <app_name>`.
- [x] **PLAT-MAC-014**: When `MacPlatform` activates a terminal application that was already the frontmost application, the system shall synthesize a title-bar click on its focused window; when it was not already frontmost, the system shall not synthesize that click.
- [x] **PLAT-MAC-015**: If `MacPlatform` cannot find a running process for the terminal application, then the system shall attempt `open -a <app_name>` as a launch and shall return that command's error to the caller.
- [x] **PLAT-MAC-016**: When `navigate_to_pane` is called on `MacPlatform`, the system shall activate the named terminal application and then focus the named tmux pane, returning any error from either step.

## macOS — suppression mechanics

- [x] **PLAT-MAC-017**: When `should_suppress_notification` is called on `MacPlatform` and the terminal application is not the frontmost application, the system shall not suppress.
- [x] **PLAT-MAC-018**: When `should_suppress_notification` is called on `MacPlatform` and the terminal application has no window on the current Space, the system shall not suppress.
- [x] **PLAT-MAC-019**: When `should_suppress_notification` is called on `MacPlatform` for a session with a tmux pane, and the terminal is frontmost and present on the current Space, the system shall suppress exactly when that pane is fully focused.
- [x] **PLAT-MAC-020**: When `should_suppress_notification` is called on `MacPlatform` for a session with no tmux pane, and the terminal is frontmost and present on the current Space, the system shall suppress exactly when the terminal application has exactly one window.
- [x] **PLAT-MAC-021**: The system shall count macOS terminal windows via the `kAXWindowsAttribute` Accessibility API, returning 0 when Accessibility is untrusted or the query fails, which yields no suppression.
- [x] **PLAT-MAC-022**: If the macOS window list query for Space membership returns no result, then the system shall treat the terminal as present on the current Space.
- [x] **PLAT-MAC-023**: If the macOS terminal application cannot be found among running applications, then the system shall not suppress the notification.

## macOS — prerequisites

- [x] **PLAT-MAC-024**: When the daemon starts on macOS, the system shall check Accessibility trust with the system permission prompt enabled, and shall warn without failing when trust is not granted.

## Linux — notification dispatch

- [x] **PLAT-LINUX-001**: When `send_notification` is called on `LinuxPlatform`, the system shall send a freedesktop D-Bus notification via `notify-rust` with the title as summary and the application name `"botsignal"`.
- [x] **PLAT-LINUX-002**: When a notification is sent on Linux with a subtitle, the system shall set the body to `"{subtitle}\n{message}"`; when there is no subtitle, the body shall be the message alone.
- [x] **PLAT-LINUX-003**: When `send_notification` is called on `LinuxPlatform`, the system shall register exactly one D-Bus action, `("focus", "Focus")`, on the notification.
- [x] **PLAT-LINUX-004**: When `send_notification` is called on `LinuxPlatform` for a session whose prior D-Bus notification id is known, the system shall pass that id so the notification server replaces the earlier notification in place.
- [x] **PLAT-LINUX-005**: When a Linux notification is shown successfully, the system shall record its D-Bus id against the session id.
- [x] **PLAT-LINUX-006**: When `send_notification` is called on `LinuxPlatform` with a `sound` value, the system shall map `"none"` to a suppress-sound hint, a value beginning with `/` to a sound-file hint, `"default"` to the named sound `message-new-instant`, and any other value to that name as a named sound.

## Linux — click-to-focus

- [x] **PLAT-LINUX-007**: When a Linux notification is shown successfully, the system shall spawn a thread that waits for its action and, on the `"focus"` action, sends the notification's pane id and terminal app onto the platform's internal action channel.
- [x] **PLAT-LINUX-008**: While `LinuxPlatform::run_poll_loop` finds the action channel empty, the system shall sleep 100 ms between polls; when the channel is disconnected, the loop shall return.
- [x] **PLAT-LINUX-009**: When `LinuxPlatform::run_poll_loop` receives a focus action, the system shall re-evaluate suppression and skip activation and pane focus when the result is to suppress; otherwise it shall activate the terminal window and then focus the tmux pane.
- [ ] **PLAT-LINUX-010**: If the Linux action channel is full when a focus action arrives, then the system shall log that the click was dropped.

## Linux — window management

- [x] **PLAT-LINUX-011**: When `LinuxPlatform` activates a terminal window, the system shall run `xdotool search --class <wm_class>`, take the first returned window id, and run `xdotool windowactivate <id>`.
- [x] **PLAT-LINUX-012**: If `xdotool search --class` fails or returns no window id, then Linux terminal activation shall return a not-found error.
- [x] **PLAT-LINUX-013**: The system shall map terminal application names to X11 WM_CLASS values as Ghostty→`ghostty`, Alacritty→`Alacritty`, kitty→`kitty`, WezTerm→`org.wezfurlong.wezterm`, and iTerm2→`iTerm2`, passing any unrecognized name through unchanged.
- [x] **PLAT-LINUX-014**: The system shall determine whether the terminal is frontmost on Linux by running `xdotool getactivewindow` followed by `getwindowclassname` and comparing the result exactly against the terminal's WM_CLASS, reporting not-frontmost on any command failure.
- [x] **PLAT-LINUX-015**: The system shall count Linux terminal windows as the number of non-blank lines returned by `xdotool search --class <wm_class>`, returning 0 on command failure.
- [x] **PLAT-LINUX-016**: When `navigate_to_pane` is called on `LinuxPlatform`, the system shall activate the terminal window via `xdotool` and then focus the named tmux pane, returning any error from either step.
- [ ] **PLAT-LINUX-017**: When `LinuxPlatform` activates a terminal window, the system shall reject an app name that is empty or begins with `-` before passing it to `xdotool`.

## Linux — suppression mechanics and prerequisites

- [x] **PLAT-LINUX-018**: When `should_suppress_notification` is called on `LinuxPlatform` for a session with a tmux pane, the system shall suppress exactly when that pane is fully focused and the terminal is the frontmost window.
- [x] **PLAT-LINUX-019**: When `should_suppress_notification` is called on `LinuxPlatform` for a session with no tmux pane, the system shall suppress exactly when the terminal is the frontmost window and has exactly one window.
- [x] **PLAT-LINUX-020**: When the daemon starts on Linux, the system shall check for `xdotool` by running `which xdotool` and shall warn — without failing startup — when that check errors, stating that terminal activation and window focusing will not work.

## Linux — test observability

- [x] **PLAT-LINUX-021**: `LinuxPlatform` shall provide a recording mode in which `send_notification` records the notification's summary, body, and application name for later inspection instead of contacting D-Bus, and `run_poll_loop` returns immediately.
- [x] **PLAT-LINUX-022**: `LinuxPlatform` shall record its prerequisite warnings in a drainable buffer in addition to logging them.

## Deferred

- [D] **PLAT-LINUX-023**: The system shall bound the number of outstanding Linux notification action threads and shall discard the oldest outstanding notification when that bound is reached.
- [D] **PLAT-LINUX-024**: The system shall discard a session's stored D-Bus notification id once its notification is no longer replaceable, so the id map does not grow for the daemon's lifetime.
- [D] **PLAT-LINUX-025**: The system shall support terminal activation and frontmost detection under Wayland in addition to X11.

## Cross-platform tmux utilities

- [x] **PLAT-TMUX-001**: The system shall accept a tmux pane id only when it matches `%` followed by one or more ASCII digits, and shall reject any other value with an invalid-input error.
- [x] **PLAT-TMUX-002**: The system shall reject an application name that is empty or begins with `-` with an invalid-input error.
- [x] **PLAT-TMUX-003**: When focusing a tmux pane, the system shall validate the pane id and then run `tmux switch-client -t <pane_id>`, `tmux select-window -t <pane_id>`, and `tmux select-pane -t <pane_id>` in that order, aborting on the first command that fails.
- [x] **PLAT-TMUX-004**: The system shall determine tmux pane focus with a single `tmux display-message -p -t <pane_id> "#{session_attached} #{window_active} #{pane_active}"` call and shall report the pane as focused only when the output yields exactly three values that are all `1`.
- [x] **PLAT-TMUX-005**: If the pane id is invalid, the tmux command cannot be run, or it exits non-zero, then the pane focus check shall report the pane as not focused so that the notification is sent.
- [x] **PLAT-TMUX-006**: The system shall run every subprocess in this segment through a `CommandRunner` trait providing `run` (which converts a non-zero exit into an error) and `run_with_output` (which returns the raw output without status conversion), with a real implementation and a no-op implementation available.
- [x] **PLAT-TMUX-007**: When resolving a pane's tmux context, the system shall query the pane's session and window names and return no context when the pane id is invalid, tmux is unavailable, or the command fails.
- [x] **PLAT-TMUX-008**: The system shall build a map from tmux pane shell PID to pane id via `tmux list-panes -a`, returning an empty map when tmux is unavailable or the command fails.
