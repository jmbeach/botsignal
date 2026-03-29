## 1. Platform Trait and Module Structure

- [ ] 1.1 Create `src/platform/mod.rs` with the `Platform` trait definition (`check_prerequisites`, `send_notification`, `run_poll_loop`, `navigate_to_pane`, `should_suppress_notification`)
- [ ] 1.2 Create `NoopPlatform` in `src/platform/mod.rs` (not behind `#[cfg]` — needed for tests on all platforms)
- [ ] 1.3 Add `#[cfg]`-gated re-exports: `MacPlatform` as `DefaultPlatform` on macOS, `LinuxPlatform` on Linux, `NoopPlatform` on other
- [ ] 1.4 Add `mod platform;` to `src/lib.rs`

## 2. Gate macOS Dependencies in Cargo.toml

- [ ] 2.1 Move `alerter_rs`, `objc2`, `objc2-foundation`, `objc2-app-kit`, `accessibility-sys`, `core-foundation` under `[target.'cfg(target_os = "macos")'.dependencies]`
- [ ] 2.2 Add `notify-rust = "4"` under `[target.'cfg(target_os = "linux")'.dependencies]`

## 3. Extract MacPlatform

- [ ] 3.1 Create `src/platform/macos.rs` with `MacPlatform` struct holding internal `CommandRunner`, `PendingList` (VecDeque), and shared state
- [ ] 3.2 Move `MacNotifier` logic into `MacPlatform::send_notification` (including internal dedup via `Alerter::remove` and pending list management)
- [ ] 3.3 Move `NotificationPoller::spawn_polling_thread` loop body into `MacPlatform::run_poll_loop` (including frontmost PID snapshotting, `try_wait`, suppress check, activate, title bar click, focus tmux pane)
- [ ] 3.4 Move `activate_terminal`, `frontmost_pid`, `ax_raise_window`, `ax_click_titlebar`, `click_window_titlebar`, `ax_get_app_and_window`, `AXAppWindow` into `macos.rs` as internal functions
- [ ] 3.5 Move `check_accessibility_permissions` into `MacPlatform::check_prerequisites`
- [ ] 3.6 Move `should_suppress_notification`, `ax_window_count`, and `find_app_pid` into `MacPlatform::should_suppress_notification` as internal logic
- [ ] 3.7 Implement `MacPlatform::navigate_to_pane` (activate terminal via macOS APIs + `focus_tmux_pane`)
- [ ] 3.8 Gate all macOS `use` statements behind `#[cfg(target_os = "macos")]`

## 4. Implement LinuxPlatform

- [ ] 4.1 Create `src/platform/linux.rs` with `LinuxPlatform` struct holding internal `CommandRunner`, `mpsc::Sender/Receiver`, and `HashMap<String, u32>` for D-Bus notification ID tracking
- [ ] 4.2 Implement `send_notification`: create notification with "Focus" D-Bus action via `notify-rust`, store D-Bus notification ID for dedup, spawn thread calling `wait_for_action_blocking` that sends result to mpsc channel
- [ ] 4.3 Implement notification dedup: close prior notification via stored D-Bus ID before sending new one
- [ ] 4.4 Implement `run_poll_loop`: `try_recv` on mpsc channel each cycle, on "Focus" action call `should_suppress_notification` then `xdotool windowactivate` + `focus_tmux_pane`
- [ ] 4.5 Implement `navigate_to_pane`: activate via `xdotool search --class <wm_class>` + `xdotool windowactivate <id>`, then `focus_tmux_pane`
- [ ] 4.6 Implement hardcoded terminal name → WM_CLASS mapping (`wm_class_for`)
- [ ] 4.7 Implement `should_suppress_notification`: check frontmost window class via `xdotool getactivewindow getwindowclassname`, compare to WM_CLASS; for tmux panes also call `is_pane_focused`; for non-tmux check window count via `xdotool search --class`
- [ ] 4.8 Implement `check_prerequisites`: check for `xdotool` in `$PATH`, log warning if missing

## 5. Clean Up tmux.rs

- [ ] 5.1 Delete `NativeAppActivator` trait and all impls (`RealNativeAppActivator`, `NoopNativeAppActivator`, `MockNativeAppActivator`)
- [ ] 5.2 Delete `activate_terminal`, `frontmost_pid`, all `ax_*` functions, `AXAppWindow`, `check_accessibility_permissions`, `should_suppress_notification` from `tmux.rs`
- [ ] 5.3 Verify remaining `tmux.rs` contains only cross-platform code: `validate_pane_id`, `validate_app_name`, `TmuxContext`, `resolve_tmux_context`, `build_pane_pid_map`, `CommandRunner` + impls, `focus_tmux_pane`, `is_pane_focused`

## 6. Clean Up models.rs

- [ ] 6.1 Delete `Notifier` trait, `MacNotifier`, `NoopNotifier`
- [ ] 6.2 Delete `PendingNotification`, `PendingList`, `enforce_pending_limit`, `remove_pending_for_session`, `NotificationPoller`
- [ ] 6.3 Update `State` struct: remove `notifier`, `pending_list`, `command_runner`, `app_activator`; add `platform: Arc<dyn Platform>`
- [ ] 6.4 Update `State::default()` to construct `DefaultPlatform` and spawn poll loop thread
- [ ] 6.5 Update `State::with_notifier` → `State::with_platform` (and `with_notifier_and_pending` → delete)

## 7. Update Routes

- [ ] 7.1 Update `POST /notify` handler: remove pending list dedup, call `platform.should_suppress_notification()` and `platform.send_notification()` instead of using `notifier`/`app_activator`/`command_runner`
- [ ] 7.2 Update `POST /navigate` handler: call `platform.navigate_to_pane()` instead of `activate_terminal` + `focus_tmux_pane` directly

## 8. Update Tests

- [ ] 8.1 Update all test helpers using `State::with_notifier` → `State::with_platform(NoopPlatform)`
- [ ] 8.2 Rewrite suppress notification tests as `MacPlatform` unit tests with mock `CommandRunner`
- [ ] 8.3 Add `LinuxPlatform` unit tests: notification sending (mock D-Bus), activation (verify correct xdotool commands via mock `CommandRunner`), suppression logic
- [ ] 8.4 Add route-level tests using `NoopPlatform` / `MockPlatform`
- [ ] 8.5 Verify all existing tests pass on macOS with refactored module structure

## 9. Validation

- [ ] 9.1 Verify the project compiles on macOS
- [ ] 9.2 Verify the project compiles and runs on Ubuntu (full end-to-end: notifications, click-to-focus, navigate, suppression)
