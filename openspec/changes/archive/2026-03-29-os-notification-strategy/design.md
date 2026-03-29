## Context

Claudewatch is a Rust daemon that monitors Claude Code sessions and delivers desktop notifications when Claude needs attention. Today, the entire notification and terminal-focus pipeline is hardcoded to macOS:

- **Notifications**: `MacNotifier` wraps `alerter_rs::Alerter`, a macOS-only notification binary that supports click callbacks via stdout polling.
- **Terminal focusing**: `activate_terminal()` in `tmux.rs` uses `NSWorkspace` to find running apps, macOS Accessibility APIs (`AXUIElement`) to raise windows, and CoreGraphics to synthesize mouse clicks on title bars.
- **Notification suppression**: `should_suppress_notification()` uses `frontmost_pid()` (NSWorkspace) and `window_count()` (Accessibility API) to detect if the user is already looking at the relevant pane.

These subsystems have trait abstractions (`Notifier`, `NativeAppActivator`, `CommandRunner`) used for testing, but the traits leak macOS concepts (PIDs, window counts via AX). The notification poller loop also hardcodes macOS-specific sequencing (PID snapshotting before `try_wait()`).

## Goals / Non-Goals

**Goals:**
- Make claudewatch compile and run on Linux with functional notifications, click-to-focus, and terminal activation
- Preserve all existing macOS behavior unchanged
- Use compile-time platform selection (`#[cfg]`) — no runtime overhead
- Consolidate all OS-specific behavior behind a single `Platform` trait
- Simplify `State` by removing infrastructure fields that aren't actual state

**Non-Goals:**
- Windows support (deferred until demand exists)
- Wayland support (X11/xdotool only for initial Linux support)
- Changing the HTTP API or CLI interface
- Adding CI (but must validate on Ubuntu before merging)

## Decisions

### 1. Single unified `Platform` trait replaces multiple abstractions

Consolidate `Notifier`, `NativeAppActivator`, the notification poller loop, and `should_suppress_notification` into one trait:

```rust
pub trait Platform: Send + Sync + 'static {
    fn check_prerequisites(&self);
    fn send_notification(&self, title: &str, subtitle: Option<&str>, message: &str,
                         session_id: &str, pane_id: Option<&str>, terminal_app: &str);
    fn run_poll_loop(&self);
    fn navigate_to_pane(&self, app_name: &str, pane_id: &str) -> Result<(), std::io::Error>;
    fn should_suppress_notification(&self, tmux_pane: Option<&str>, terminal_app: &str) -> bool;
}
```

**Rationale**: The previous multi-trait design leaked macOS concepts into the trait interfaces (PIDs, window counts, frontmost app). The poller loop had macOS-specific sequencing (PID snapshot before `try_wait()`) that doesn't apply to Linux. A single `Platform` trait lets each OS own its entire flow without forcing Linux to fit macOS's activation model.

**Deleted traits/types**: `Notifier`, `NativeAppActivator`, `MacNotifier`, `RealNativeAppActivator`, `NoopNativeAppActivator`, `MockNativeAppActivator`, `PendingNotification`, `PendingList`, `NotificationPoller`.

**Kept**: `CommandRunner` trait (used internally by platform impls and by cross-platform tmux functions).

### 2. Compile-time strategy selection via `#[cfg(target_os)]`

`src/platform/mod.rs` re-exports a type alias:

```rust
#[cfg(target_os = "macos")]
pub use macos::MacPlatform as DefaultPlatform;

#[cfg(target_os = "linux")]
pub use linux::LinuxPlatform as DefaultPlatform;

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub use noop::NoopPlatform as DefaultPlatform;
```

**Rationale**: Zero runtime cost, compiler eliminates dead code, platform-specific dependencies don't bloat other builds. The platform never changes at runtime.

### 3. Platform owns all internal state and dependencies

Each platform impl is constructed at startup with its own `CommandRunner`. Internal state (pending notification queues, D-Bus IDs, mpsc channels) is fully encapsulated. `State` holds only `Arc<dyn Platform>` — no `pending_list`, `command_runner`, `app_activator`, or `notifier`.

```rust
pub struct State {
    pub sessions: HashMap<String, Session>,
    pub stale_candidates: HashSet<String>,
    pub terminal_app: String,
    pub platform: Arc<dyn Platform>,
    pub tmux_resolver: TmuxResolver,
    pub broadcast_tx: broadcast::Sender<StateEvent>,
}
```

**Rationale**: These infrastructure pieces aren't mutable state — they're dependency injection. The platform encapsulates them so `State` only contains actual state.

### 4. Notification dedup is internal to `send_notification`

The notify route no longer manages `PendingList` or calls `remove_pending_for_session`. It just calls `platform.send_notification()`, which handles dedup internally:
- macOS: calls `Alerter::remove(session_id)` and removes from internal pending VecDeque
- Linux: closes prior notification via stored D-Bus notification ID

### 5. macOS frontmost PID snapshotting stays inside `MacPlatform`

The PID snapshot before `try_wait()` is a macOS-specific timing concern. `MacPlatform::run_poll_loop()` handles this internally. Linux's `run_poll_loop` has its own flow (mpsc channel + xdotool activation) with no PID snapshotting.

### 6. Linux notifications: `notify-rust` with per-notification threads for click actions

- `send_notification`: creates notification with a "Focus" D-Bus action, calls `show()`, spawns a thread that calls `wait_for_action_blocking()` and sends the result to an internal `mpsc::Sender`
- `run_poll_loop`: calls `try_recv` on the mpsc channel each cycle, runs `xdotool` activation + `focus_tmux_pane` on click
- Dedup: maintains `HashMap<String, u32>` mapping session_id → D-Bus notification ID, closes old notification before sending new one

**Rationale**: Mirrors the macOS model (non-blocking poll of multiple in-flight notifications) using `notify-rust`'s blocking action API + threads + channel.

### 7. Linux terminal activation: `xdotool` with WM_CLASS matching (X11 only)

`xdotool search --class <wm_class>` to find window IDs, `xdotool windowactivate <id>` to activate. WM_CLASS is stable (unlike window titles which change with cwd/command).

Hardcoded mapping from terminal app name to WM_CLASS inside `LinuxPlatform`:

```rust
fn wm_class_for(app_name: &str) -> &str {
    match app_name {
        "Ghostty" => "ghostty",
        "Alacritty" => "Alacritty",
        "kitty" => "kitty",
        "WezTerm" => "org.wezfurlong.wezterm",
        "iTerm2" => "iTerm2",
        other => other,
    }
}
```

**Rationale**: WM_CLASS is set by the application and stays constant, unlike window titles. `xdotool` handles both window lookup and activation, so `wmctrl` is not needed.

### 8. Linux notification suppression

`should_suppress_notification` on Linux:
- Check if terminal is frontmost via `xdotool getactivewindow getwindowclassname`, compare to WM_CLASS
- For tmux sessions: also call `is_pane_focused()` (shared cross-platform tmux function)
- For non-tmux sessions: count windows via `xdotool search --class <wm_class> | wc -l`

### 9. Flat module structure

```
src/
├── platform/
│   ├── mod.rs      # Platform trait, NoopPlatform, #[cfg] re-exports
│   ├── macos.rs    # MacPlatform (all macOS code extracted from models.rs + tmux.rs)
│   └── linux.rs    # LinuxPlatform (notify-rust + xdotool)
```

**Rationale**: With a single `Platform` trait, each platform is one impl file. No need for subdirectories. Can split later if files get too large.

### 10. `tmux.rs` becomes cross-platform utility module

After extraction, `tmux.rs` retains only cross-platform tmux operations:
- `validate_pane_id`, `validate_app_name`
- `TmuxContext`, `resolve_tmux_context`
- `build_pane_pid_map`
- `CommandRunner` trait + `RealCommandRunner` + `NoopCommandRunner`
- `focus_tmux_pane`
- `is_pane_focused`

All macOS-specific code (`ax_*` functions, `frontmost_pid`, `check_accessibility_permissions`, `activate_terminal`, `should_suppress_notification`, `NativeAppActivator` + impls) moves to `platform/macos.rs`.

### 11. Testing strategy

- **Platform-specific unit tests**: `MacPlatform` and `LinuxPlatform` each have unit tests that mock their internal dependencies (mock `CommandRunner` for xdotool/tmux commands)
- **Route-level tests**: Use `NoopPlatform` or `MockPlatform` with configurable return values
- **`NoopPlatform`**: Lives in `platform/mod.rs`, not behind any `#[cfg]` gate — needed for tests on all platforms
- **Existing test mocks**: `NoopCommandRunner` stays for tmux utility tests

## Risks / Trade-offs

- **[X11 only on Linux]** → `xdotool` requires X11. Wayland compositors are not supported. Mitigation: document the requirement; notifications still work on Wayland, only activation is X11-dependent.
- **[Linux notification click variance]** → D-Bus notification actions behave differently across GNOME, KDE, dunst, etc. Mitigation: click-to-focus is best-effort on Linux; the user can always use `claudewatch navigate` or the web UI.
- **[xdotool must be installed]** → External dependency on Linux. Mitigation: `check_prerequisites()` warns at startup if missing.
- **[WM_CLASS mapping maintenance]** → New terminals require adding to the hardcoded map. Mitigation: fallback to raw app name; same terminals we already detect.
- **[Thread per notification on Linux]** → One thread per in-flight notification for `wait_for_action_blocking`. Mitigation: max ~100 pending (matching current macOS limit), threads are mostly blocked in D-Bus wait, cheap.
- **[Large macos.rs]** → ~400+ lines of macOS-specific code in one file. Mitigation: can split into `macos/` directory later if needed.
