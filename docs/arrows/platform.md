# Arrow: platform

OS-specific mechanics for desktop notifications, terminal activation, tmux pane focus, and focus detection, behind the `Platform` trait.

## Status

**MAPPED** - 2026-08-02. The LLD and 67 EARS specs were drafted from a line-by-line reading of `src/platform/mod.rs`, `src/platform/macos.rs`, `src/platform/linux.rs`, `src/tmux.rs`, and `src/icon.rs`. Four specs are open gaps and three are deferred. Spec-to-test verification has not been run.

## References

### HLD
- `docs/high-level-design.md` — the click-to-focus goal and the Wayland non-goal.

### LLD
- `docs/intent/platform/platform-design.md`

### EARS
- `docs/intent/platform/platform-specs.md` (67 specs)

### Tests
- `tests/cargo_gating_tests.rs` — target-gated dependency compilation
- `tests/linux_prerequisites_tests.rs` — `which xdotool` prerequisite warning
- `tests/click_focus_tests.rs` — macOS click-to-focus poll loop scenarios
- `tests/linux_notification_content_tests.rs` — Linux notification content mapping (does not compile on Linux)
- `tests/linux_wm_class_tests.rs` — terminal-app-to-WM_CLASS mapping
- `tests/platform_navigate_route_tests.rs` — `navigate_to_pane` via the `/navigate` route
- `tests/pane_focus_tests.rs` — `is_pane_focused` / tmux focus check
- `tests/platform_trait_tests.rs` — `Platform` trait shape and `NoopPlatform` contract
- `tests/platform_notify_route_tests.rs` — `send_notification` via the `/notify` route
- `tests/platform_sound_tests.rs` — per-OS sound value mapping
- `tests/suppress_notification_tests.rs` — the pure suppression functions (macOS)
- `tests/state_platform_tests.rs` — `Arc<dyn Platform>` on `State`
- `tests/suppress_notify_integration_tests.rs` — suppression through the notify route
- `tests/tmux_cleanup_tests.rs` — `focus_tmux_pane` and pane-id validation

### Code
- `src/platform/mod.rs` (`Platform` trait, `DefaultPlatform`, `NoopPlatform`)
- `src/platform/macos.rs` (`MacPlatform`)
- `src/platform/linux.rs` (`LinuxPlatform`)
- `src/tmux.rs` (`CommandRunner`, pane/app-name validation, `focus_tmux_pane`, `is_pane_focused`)
- `src/icon.rs` (`ensure_icon_on_disk`)

## Architecture

**Purpose:** Carry the click-to-focus promise end to end on whichever OS the daemon runs on — send a native notification, notice when the user clicks it, bring the terminal application forward, and drive tmux to the right pane — behind one trait so the rest of the daemon never branches on OS.

**Key Components:**
1. `Platform` trait (`src/platform/mod.rs`) — five methods (`check_prerequisites`, `send_notification`, `run_poll_loop`, `navigate_to_pane`, `should_suppress_notification`), selected at compile time via `cfg(target_os)` into `MacPlatform`, `LinuxPlatform`, or `NoopPlatform`.
2. `MacPlatform` (`src/platform/macos.rs`) — `alerter_rs`-backed notifications, a polled click loop over retained handles, Accessibility-API-driven suppression and activation.
3. `LinuxPlatform` (`src/platform/linux.rs`) — `notify-rust`/D-Bus notifications, a push-based click channel fed by per-notification threads, `xdotool`-driven activation and suppression.
4. `src/tmux.rs` — the OS-independent pieces both backends share: `CommandRunner` injection seam, pane-id/app-name validation, the three-command focus sequence, and the focus check.
5. `src/icon.rs` — materializes the bundled logo to a cache-dir path so both notification backends can reference it by file path.

## EARS Coverage

| Category | Spec IDs | Implemented | Deferred | Gaps |
|----------|----------|-------------|----------|------|
| Platform abstraction and selection | PLAT-001 to PLAT-010 | 9 | 0 | 1 |
| macOS — notification dispatch, poll loop, activation, suppression, prerequisites | PLAT-MAC-001 to PLAT-MAC-024 | 23 | 0 | 1 |
| Linux — notification dispatch, click-to-focus, window management, suppression, prerequisites, test observability | PLAT-LINUX-001 to PLAT-LINUX-022 | 20 | 0 | 2 |
| Linux — deferred | PLAT-LINUX-023 to PLAT-LINUX-025 | 0 | 3 | 0 |
| Cross-platform tmux utilities | PLAT-TMUX-001 to PLAT-TMUX-008 | 8 | 0 | 0 |

**Summary:** 60 of 67 specs implemented; 3 deferred; 4 open gaps.

## Key Findings

1. **`tests/linux_notification_content_tests.rs` does not compile on Linux** — all four tests call `send_notification` with six arguments against the seven-argument trait method (the trailing `sound` parameter is missing). `cfg(target_os = "linux")` hides the failure on macOS CI, so the content mapping the tests were written to pin (`PLAT-LINUX-001` to `PLAT-LINUX-003`) is unverified in practice on the only OS where the test runs at all.
2. **Linux activation has no app-name guard** — `PLAT-LINUX-017` is open: `LinuxPlatform`'s activation path never calls `validate_app_name` before handing the name to `xdotool`, unlike the macOS path (`PLAT-MAC-012`), which rejects empty names and names starting with `-` before calling `open -a`. `validate_app_name` itself lives in `tmux.rs` and is available; Linux simply never calls it.
3. **macOS drops a click on a transient error** — `PLAT-MAC-011` is open: `try_wait()` returning `Err` is treated as "done," and the pending notification handle is discarded along with the user's click, with no retry.
4. **Linux silently drops a click when its channel is full** — `PLAT-LINUX-010` is open: the bounded (256-entry) mpsc channel's `try_send` failure is not logged, so a burst of clicks beyond capacity vanishes without a trace.
5. **No warning when the daemon lands on `NoopPlatform`** — `PLAT-010` is open: a build on an unsupported target (Windows, BSD) silently never notifies and never focuses; the daemon starts clean with no indication that click-to-focus is unavailable.
6. **The two backends diverge in ways that are not accidental** — per the LLD's asymmetry list: macOS has Space awareness, an Accessibility permission prompt, a pre-click PID snapshot, app-name validation on activation, a bounded pending queue, and unit tests; Linux has a recording test mode, full `CommandRunner` injection (macOS calls NSWorkspace/AX directly and is not fakeable), push-based delivery, and richer sound handling. Suppression itself evaluates checks in a different order on each OS (frontmost→Space→pane/count on macOS, pane→frontmost on Linux).
7. **`RecordingCommandRunner` leaks memory in Linux production builds** — it wraps the command runner in *all* Linux modes, including production, appending every executed command to a `Vec` that nothing ever drains, and uses a bare `.unwrap()` on its lock unlike every other lock site in the crate.
8. **`pending_ids` on Linux never shrinks** — one entry accumulates per session id for the daemon's lifetime (`PLAT-LINUX-024`, deferred).
9. **One detached, unjoined thread per Linux notification** — blocked in `wait_for_action` with no cap; a notification the user ignores leaks a thread (`PLAT-LINUX-023`, deferred).
10. **The poll loop thread is unstoppable** — `State::default()` spawns `run_poll_loop` detached with no shutdown handle; constructing `State` twice leaks a second loop, and the macOS loop has no exit condition at all (Linux's exits when its channel disconnects).
11. **Wayland is out of scope by design** — `PLAT-LINUX-025` (deferred): all Linux window inspection goes through `xdotool`, i.e. X11 only. Under Wayland, frontmost detection returns `false` (suppression never fires) and activation silently fails; the HLD lists this as a non-goal.
12. **`LinuxPlatform` has no unit tests of its own** — macOS has five, all against the pure suppression function; no FFI is tested on either side.
13. **Test-only API sits unguarded on the production `LinuxPlatform` type** — `new_recording`, `drain_sent_notifications`, `recorded_commands`, and `drain_prerequisite_warnings` have no `#[cfg(test)]`, and `new`/`with_command_runner` are near-duplicates.

## Work Required

### Must Fix
1. Fix `tests/linux_notification_content_tests.rs` — add the missing `sound` argument so the four tests compile on Linux and actually exercise `PLAT-LINUX-001` to `PLAT-LINUX-003`.
2. `PLAT-LINUX-017` — reject an app name that is empty or starts with `-` before invoking `xdotool`, matching the macOS guard.
3. `PLAT-MAC-011` — retain the pending notification entry on a `try_wait()` error instead of discarding it, so a transient error does not lose the user's click.
4. `PLAT-LINUX-010` — log when a focus action is dropped because the action channel is full.

### Should Fix
5. `PLAT-010` — warn at daemon startup when `DefaultPlatform` resolves to `NoopPlatform`, so an unsupported-target build is not silently notification-free.
6. Bound outstanding Linux notification action threads (`PLAT-LINUX-023`, deferred) and stop `RecordingCommandRunner` from accumulating an unbounded command log in production Linux builds.
7. Shrink `pending_ids` once a Linux notification is no longer replaceable (`PLAT-LINUX-024`, deferred).
8. Give the poll loop thread a shutdown handle instead of spawning it detached from `State::default()`.

### Nice to Have
9. Add `LinuxPlatform` unit tests beyond content/prerequisite recording, mirroring the five macOS suppression-function tests.
10. Gate the test-only `LinuxPlatform` API behind `#[cfg(test)]` and consolidate `new`/`with_command_runner`.
11. Decide and document a stated fail-open-versus-fail-closed policy, since it currently varies by call (`has_window_on_current_space` fails toward suppressing; `ax_window_count` and `find_app_pid` fail toward notifying).
12. Revisit Wayland support (`PLAT-LINUX-025`, deferred) as a second Linux activation strategy, not a patch to the X11 one.
