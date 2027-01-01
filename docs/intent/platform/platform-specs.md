---
parent: high-level-design
prefix: PLAT
---

# Platform — EARS Specs

## Platform abstraction and selection

- [x] **PLAT-001**: The system shall route all OS-specific behavior — desktop notifications, terminal activation, pane focus, and focus detection — through a `Platform` trait exposing `check_prerequisites`, `send_notification`, `run_poll_loop`, `navigate_to_pane`, `should_suppress_notification`, `dismiss_notification`, `dismiss_notification_sent_before`, `has_pending_notification`, and `end_notifications`, with no OS-specific code outside the platform implementations.
- [x] **PLAT-002**: The `Platform` trait shall be object-safe and `Send + Sync + 'static` so the daemon can hold it as `Arc<dyn Platform>`.
- [x] **PLAT-003**: The system shall bind `DefaultPlatform` to `MacPlatform` when the crate is compiled for macOS, and to `NoopPlatform` when it is compiled for any other target.
- [x] **PLAT-004**: Each `Platform` implementation shall hold its own internal working state (such as the pending notification queue and command runner), and `State` shall hold no platform working state.
- [x] **PLAT-005**: `NoopPlatform` shall be compiled on every target, unguarded by `cfg`, and shall implement `send_notification` and `run_poll_loop` as no-ops, `navigate_to_pane` as `Ok(())`, `should_suppress_notification` as `false` so that it never suppresses a notification, `dismiss_notification` and `dismiss_notification_sent_before` as no-ops, `has_pending_notification` as `false`, `end_notifications` as a no-op, and `check_prerequisites` as a no-op when compiled for macOS.
- [x] **PLAT-006**: When the daemon constructs `State`, it shall spawn a dedicated OS thread running the selected platform's `run_poll_loop`.
- [x] **PLAT-007**: If a platform prerequisite is missing at daemon startup, then the system shall emit a warning and shall continue starting the daemon.
- [x] **PLAT-011**: The `Platform` trait shall provide a default `end_notifications` that does nothing, for implementations that hold no notifications.
- [x] **PLAT-008**: The system shall declare the macOS-only crates (`alerter_rs`, `objc2`, `objc2-foundation`, `objc2-app-kit`, `accessibility-sys`, `core-foundation`) only under `[target.'cfg(target_os = "macos")'.dependencies]`, so that they are not compiled for any other target.
- [x] **PLAT-009**: When a notification backend requires an icon, the system shall write the bundled logo to `<cache_dir>/botsignal/logo.png` if it is not already present and reference it by path, and shall send the notification without an icon if that write fails.
- [x] **PLAT-010**: When `check_prerequisites` is called on `NoopPlatform` in a build for any target other than macOS, the system shall write a warning to stderr, regardless of log-level configuration, stating that desktop notifications and click-to-focus are unavailable on this platform and that macOS is the only supported platform.

## macOS — notification dispatch

- [x] **PLAT-MAC-001**: When `send_notification` is called on `MacPlatform`, the system shall first dismiss the session's notification as `dismiss_notification` does (PLAT-MAC-028).
- [x] **PLAT-MAC-028**: When `dismiss_notification` is called on `MacPlatform`, the system shall remove that session's entries from its pending queue, ending each entry's `alerter` process, and only then remove any live notification for that session by running `alerter --remove <session_id>` within the removal limit (PLAT-MAC-041), reporting a removal that fails on stderr, and shall send no notification.
- [x] **PLAT-MAC-002**: When `send_notification` is called on `MacPlatform`, the system shall send via `alerter_rs` with the notification grouped by `session_id`, the title as title, the message as body, the subtitle as a distinct subtitle field when present, and the on-disk icon path.
- [x] **PLAT-MAC-003**: When `send_notification` is called on `MacPlatform` with a `sound` value other than `"none"`, the system shall pass that value to `alerter_rs` as the notification sound; when the value is `"none"` or absent, it shall send no sound.
- [x] **PLAT-MAC-004**: When `MacPlatform` sends a notification successfully, the system shall retain its handle in the pending queue together with its session ID and the state passed to `send_notification`, in the same critical section dropping any entry already queued for that session, and dropping the oldest entry first whenever the queue has reached 100 entries.
- [x] **PLAT-MAC-033**: When `dismiss_notification_sent_before(session_id, before)` is called on `MacPlatform`, the system shall do nothing if a `send_notification` for that session started at or after `before`, and shall otherwise dismiss as `dismiss_notification` does (PLAT-MAC-028), deciding and dismissing without letting a send for that session start in between.
- [x] **PLAT-MAC-034**: When `dismiss_notification_sent_before(session_id, before)` on `MacPlatform` dismisses (PLAT-MAC-033), the system shall record `before` as the session's latest late dismissal, unless the time already recorded for the session is later.
- [ ] **PLAT-MAC-043**: When a `send_notification` call on `MacPlatform` is about to spawn its `alerter` process, if the session's latest late dismissal (PLAT-MAC-034) is later than the moment the session's most recently started `send_notification` call started, then the system shall spawn no `alerter` process for that call and shall add no pending entry for it, leaving a late dismissal made after that decision to PLAT-MAC-035.
- [x] **PLAT-MAC-035**: When a `send_notification` call on `MacPlatform` has added its notification to the pending queue, if the session's latest late dismissal (PLAT-MAC-034) is later than the moment the session's most recently started `send_notification` call started, then the system shall dismiss the session's notification as `dismiss_notification` does (PLAT-MAC-028), deciding and dismissing without letting a send for that session start in between.
- [x] **PLAT-MAC-029**: When `has_pending_notification(session_id, state)` is called on `MacPlatform`, the system shall return `true` if its pending queue holds an entry with that session ID and that state, and `false` otherwise, without running a subprocess.
- [x] **PLAT-MAC-036**: When `send_notification` is called on `MacPlatform`, the system shall send the notification with alerter's timeout set to 14400 seconds (4 hours).
- [x] **PLAT-MAC-005**: If sending a notification on `MacPlatform` fails, then the system shall report the failure on stderr and shall add no pending entry.

## macOS — ending notifications at exit

- [x] **PLAT-MAC-037**: When `end_notifications` is called on `MacPlatform`, the system shall mark itself closed and then, once it holds its pending-queue lock and without releasing it in between, remove every entry from its pending queue, ending each entry's `alerter` process, and only then remove each removed entry's notification by running `alerter --remove <session_id>` (PLAT-MAC-041), reporting a removal that fails or is skipped (PLAT-MAC-042) on stderr with its session ID and continuing with the remaining sessions.
- [x] **PLAT-MAC-038**: When `send_notification` is called on `MacPlatform` after `end_notifications` has been called, the system shall spawn no `alerter` process and shall add no pending entry.
- [x] **PLAT-MAC-039**: If `MacPlatform` has been marked closed when a `send_notification` call that has already spawned its `alerter` process would add its pending entry, then the system shall add no pending entry, shall end that `alerter` process, and shall then remove the session's notification by running `alerter --remove <session_id>` (PLAT-MAC-041).
- [x] **PLAT-MAC-040**: When `end_notifications` on `MacPlatform` has made its removals (PLAT-MAC-037), the system shall return once no `send_notification` call that began before `MacPlatform` was marked closed is still in progress, or at the exit deadline (PLAT-MAC-042), whichever comes first.
- [x] **PLAT-MAC-041**: If a run of `alerter --remove <session_id>` by `MacPlatform` is still in progress 2 seconds after it started, or at the exit deadline (PLAT-MAC-042) when that comes first, then the system shall end that run and report the removal as failed.
- [x] **PLAT-MAC-042**: When 2 seconds have passed since `end_notifications` was called on `MacPlatform`, the system shall stop waiting for its pending-queue lock, reporting on stderr that it ended no `alerter` process if it never held the lock, shall skip each removal not yet begun, shall stop waiting for sends in progress, and shall return.

## macOS — click-to-focus poll loop

- [x] **PLAT-MAC-006**: On each iteration of `MacPlatform::run_poll_loop`, the system shall read the frontmost application PID before calling `try_wait()` on any pending notification handle.
- [x] **PLAT-MAC-007**: When a pending macOS notification handle reports completion, the system shall treat it as a focus request only when its activation type is `@CONTENTCLICKED`, and shall discard it without focusing for any other activation type.
- [x] **PLAT-MAC-008**: When `MacPlatform::run_poll_loop` handles a focus request, the system shall re-evaluate suppression using the PID snapshotted for that iteration and shall perform no terminal activation or pane focus when the result is to suppress.
- [x] **PLAT-MAC-009**: When `MacPlatform::run_poll_loop` handles an unsuppressed focus request, the system shall activate the terminal application and then focus the notification's tmux pane.
- [x] **PLAT-MAC-010**: While `MacPlatform::run_poll_loop` has pending notification handles outstanding, the system shall sleep 100 ms between iterations; otherwise it shall sleep 500 ms.
- [x] **PLAT-MAC-011**: If `try_wait()` on a pending macOS notification handle returns an error and that error is at most the ninth in a row for that handle, then the system shall retain the pending entry and poll it again on the next iteration of `MacPlatform::run_poll_loop`.
- [x] **PLAT-MAC-025**: If `try_wait()` on a pending macOS notification handle returns an error and that error is the tenth in a row for that handle, then the system shall discard that pending entry without treating it as a focus request.
- [x] **PLAT-MAC-026**: When `try_wait()` on a pending macOS notification handle returns without an error, the system shall reset that handle's count of consecutive `try_wait()` errors to zero.
- [x] **PLAT-MAC-027**: When `try_wait()` errors on a pending macOS notification handle, the system shall report the error with its session ID on stderr for the first error of a consecutive run and for the error that causes the entry to be discarded, and shall not report the errors between them.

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

## tmux utilities

- [x] **PLAT-TMUX-001**: The system shall accept a tmux pane id only when it matches `%` followed by one or more ASCII digits, and shall reject any other value with an invalid-input error.
- [x] **PLAT-TMUX-002**: The system shall reject an application name that is empty or begins with `-` with an invalid-input error.
- [x] **PLAT-TMUX-003**: When focusing a tmux pane, the system shall validate the pane id and then run `tmux switch-client -t <pane_id>`, `tmux select-window -t <pane_id>`, and `tmux select-pane -t <pane_id>` in that order, aborting on the first command that fails.
- [x] **PLAT-TMUX-004**: The system shall determine tmux pane focus with a single `tmux display-message -p -t <pane_id> "#{session_attached} #{window_active} #{pane_active}"` call and shall report the pane as focused only when the output yields exactly three values that are all `1`.
- [x] **PLAT-TMUX-005**: If the pane id is invalid, the tmux command cannot be run, or it exits non-zero, then the pane focus check shall report the pane as not focused so that the notification is sent.
- [x] **PLAT-TMUX-006**: The system shall run every subprocess in this segment through a `CommandRunner` trait providing `run` (which converts a non-zero exit into an error) and `run_with_output` (which returns the raw output without status conversion), with a real implementation and a no-op implementation available.
- [x] **PLAT-TMUX-009**: The `CommandRunner` trait shall provide `run_with_output_timeout`, which returns the command's raw output when the command exits and its output has been collected within the given time, and otherwise kills the process if it is still running and returns a timeout error; if the process's status cannot be checked, it shall kill and reap the process before returning the error; if the command's output cannot be read, it shall return that read error rather than the output collected so far; the no-op implementation shall return an empty successful output.
- [x] **PLAT-TMUX-007**: When resolving a pane's tmux context, the system shall query the pane's session and window names and return no context when the pane id is invalid, tmux is unavailable, or the command fails.
- [x] **PLAT-TMUX-008**: The system shall build a map from tmux pane shell PID to pane id via `tmux list-panes -a`, returning an empty map when tmux is unavailable or the command fails.
