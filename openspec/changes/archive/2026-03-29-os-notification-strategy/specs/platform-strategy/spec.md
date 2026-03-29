## ADDED Requirements

### Requirement: Platform trait interface
The system SHALL define a `Platform` trait with the following methods: `check_prerequisites`, `send_notification`, `run_poll_loop`, `navigate_to_pane`, and `should_suppress_notification`. All OS-specific behavior SHALL be encapsulated behind this trait.

#### Scenario: Platform trait is the sole OS abstraction
- **WHEN** the daemon sends notifications, activates terminals, navigates to panes, or checks notification suppression
- **THEN** it SHALL do so exclusively through the `Platform` trait, with no OS-specific code outside of platform implementations

### Requirement: Compile-time platform selection
The system SHALL select a `Platform` implementation at compile time based on `#[cfg(target_os)]`. On macOS, `MacPlatform` SHALL be used. On Linux, `LinuxPlatform` SHALL be used. On unsupported platforms, `NoopPlatform` SHALL be used.

#### Scenario: macOS build
- **WHEN** the project is compiled for macOS
- **THEN** `DefaultPlatform` SHALL resolve to `MacPlatform`

#### Scenario: Linux build
- **WHEN** the project is compiled for Linux
- **THEN** `DefaultPlatform` SHALL resolve to `LinuxPlatform`

#### Scenario: Unsupported platform build
- **WHEN** the project is compiled for a platform that is neither macOS nor Linux
- **THEN** `DefaultPlatform` SHALL resolve to `NoopPlatform`, which logs warnings and takes no action

### Requirement: Platform owns internal state
Each `Platform` implementation SHALL encapsulate its own internal state (pending notification queues, D-Bus notification IDs, mpsc channels, command runners). The `State` struct SHALL NOT hold `pending_list`, `command_runner`, `app_activator`, or `notifier` fields — only `platform: Arc<dyn Platform>`.

#### Scenario: State struct contains only platform reference
- **WHEN** the daemon constructs `State`
- **THEN** `State` SHALL contain `sessions`, `stale_candidates`, `terminal_app`, `platform`, `tmux_resolver`, and `broadcast_tx` — no other infrastructure fields

### Requirement: macOS notification dispatch via alerter_rs
`MacPlatform::send_notification` SHALL send notifications via `alerter_rs::Alerter` using macOS Notification Center. It SHALL handle dedup internally by calling `Alerter::remove(session_id)` and removing from its internal pending queue before sending.

#### Scenario: macOS notification with dedup
- **WHEN** `send_notification` is called on `MacPlatform` for a session that already has a pending notification
- **THEN** the platform SHALL dismiss the existing notification, send the new one via `alerter_rs`, and store the handle in its internal pending queue

### Requirement: Linux notification dispatch via notify-rust
`LinuxPlatform::send_notification` SHALL send notifications via `notify-rust` using the D-Bus notification protocol. It SHALL register a "Focus" action on each notification. It SHALL handle dedup internally by closing the prior notification via its stored D-Bus notification ID.

#### Scenario: Linux notification with Focus action
- **WHEN** `send_notification` is called on `LinuxPlatform`
- **THEN** the platform SHALL create a notification with summary, body, and a "Focus" D-Bus action, send it via `notify-rust`, and spawn a thread calling `wait_for_action_blocking` that sends the result to an internal mpsc channel

#### Scenario: Linux notification dedup
- **WHEN** `send_notification` is called on `LinuxPlatform` for a session that already has a pending notification
- **THEN** the platform SHALL close the prior notification via its D-Bus ID before sending the new one

### Requirement: Linux notification content mapping
`LinuxPlatform` SHALL map notification fields as follows: `title` → notification summary, `message` → notification body. When `subtitle` is present, the body SHALL be `"{subtitle}\n{message}"`. The application name SHALL be "claudewatch".

#### Scenario: Linux notification with subtitle
- **WHEN** a notification is sent on Linux with title "Claude", subtitle "Session abc", and message "Claude has a question"
- **THEN** the notification SHALL have summary "Claude" and body "Session abc\nClaude has a question"

#### Scenario: Linux notification without subtitle
- **WHEN** a notification is sent on Linux with title "Claude", no subtitle, and message "Claude finished"
- **THEN** the notification SHALL have summary "Claude" and body "Claude finished"

### Requirement: macOS poll loop with PID snapshotting
`MacPlatform::run_poll_loop` SHALL snapshot the frontmost application PID before calling `try_wait()` on notification handles. This SHALL be used to determine whether the terminal was already active, controlling the title bar click behavior. The entire macOS-specific polling sequence (PID snapshot → try_wait → activate → title bar click → focus tmux pane) SHALL be encapsulated within `MacPlatform`.

#### Scenario: macOS click-to-focus with PID snapshot
- **WHEN** a notification is clicked on macOS
- **THEN** `MacPlatform::run_poll_loop` SHALL use the pre-snapshotted frontmost PID to decide whether to synthesize a title bar click, then activate the terminal and focus the tmux pane

### Requirement: Linux poll loop via mpsc channel
`LinuxPlatform::run_poll_loop` SHALL read from an internal mpsc channel for notification action results. When a "Focus" action is received, it SHALL activate the terminal via `xdotool` and focus the tmux pane.

#### Scenario: Linux click-to-focus via channel
- **WHEN** a user clicks the "Focus" action on a Linux notification
- **THEN** the per-notification thread SHALL send the action to the mpsc channel, and `run_poll_loop` SHALL receive it and execute `xdotool windowactivate` + `focus_tmux_pane`

### Requirement: Linux terminal activation via xdotool with WM_CLASS
`LinuxPlatform` SHALL activate terminal windows using `xdotool search --class <wm_class>` to find window IDs and `xdotool windowactivate <id>` to activate. The platform SHALL maintain a hardcoded mapping from terminal app names to WM_CLASS strings for known terminals (Ghostty, Alacritty, kitty, WezTerm, iTerm2), falling back to the raw app name for unknown terminals.

#### Scenario: Activate Ghostty on Linux
- **WHEN** `navigate_to_pane` is called with app name "Ghostty" on Linux
- **THEN** the platform SHALL execute `xdotool search --class ghostty` to find the window, then `xdotool windowactivate <id>` to activate it, then `focus_tmux_pane`

#### Scenario: Unknown terminal fallback
- **WHEN** `navigate_to_pane` is called with app name "MyTerminal" which has no WM_CLASS mapping
- **THEN** the platform SHALL use "MyTerminal" as the WM_CLASS argument to `xdotool search --class`

### Requirement: navigate_to_pane combines activation and pane focus
`Platform::navigate_to_pane` SHALL activate the terminal window and focus the specified tmux pane. On macOS, this SHALL use NSWorkspace/Accessibility APIs + `focus_tmux_pane`. On Linux, this SHALL use `xdotool` + `focus_tmux_pane`.

#### Scenario: Navigate on macOS
- **WHEN** `navigate_to_pane` is called on `MacPlatform` with app "Ghostty" and pane "%42"
- **THEN** the platform SHALL activate the Ghostty window via macOS APIs and focus tmux pane %42

#### Scenario: Navigate on Linux
- **WHEN** `navigate_to_pane` is called on `LinuxPlatform` with app "Ghostty" and pane "%42"
- **THEN** the platform SHALL activate the Ghostty window via `xdotool` and focus tmux pane %42

### Requirement: Platform-specific notification suppression
`Platform::should_suppress_notification` SHALL determine if a notification should be suppressed because the user is already looking at the relevant pane. Each platform SHALL implement its own "is terminal frontmost" and "window count" checks using OS-native mechanisms. The tmux pane focus check (`is_pane_focused`) SHALL be shared cross-platform.

#### Scenario: macOS suppression check
- **WHEN** `should_suppress_notification` is called on `MacPlatform` with a tmux pane
- **THEN** the platform SHALL check if the terminal is frontmost via `NSWorkspace` and if the pane is focused via tmux commands

#### Scenario: Linux suppression check
- **WHEN** `should_suppress_notification` is called on `LinuxPlatform` with a tmux pane
- **THEN** the platform SHALL check if the terminal is frontmost via `xdotool getactivewindow getwindowclassname` and if the pane is focused via tmux commands

#### Scenario: Non-tmux suppression on macOS
- **WHEN** `should_suppress_notification` is called on `MacPlatform` with no tmux pane
- **THEN** the platform SHALL suppress if the terminal is frontmost and has exactly one window (via Accessibility API)

#### Scenario: Non-tmux suppression on Linux
- **WHEN** `should_suppress_notification` is called on `LinuxPlatform` with no tmux pane
- **THEN** the platform SHALL suppress if the terminal is frontmost and has exactly one window (via `xdotool search --class`)

### Requirement: Prerequisite checks at startup
`Platform::check_prerequisites` SHALL verify OS-specific requirements at daemon startup. On macOS, it SHALL check Accessibility permissions. On Linux, it SHALL check for `xdotool` in `$PATH`. Missing prerequisites SHALL produce a warning log, not a fatal error.

#### Scenario: macOS accessibility check
- **WHEN** the daemon starts on macOS
- **THEN** `check_prerequisites` SHALL check Accessibility permissions and warn if not granted

#### Scenario: xdotool missing on Linux
- **WHEN** the daemon starts on Linux and `xdotool` is not found in `$PATH`
- **THEN** `check_prerequisites` SHALL log a warning that terminal activation and window focusing will not work

#### Scenario: xdotool available on Linux
- **WHEN** the daemon starts on Linux and `xdotool` is found in `$PATH`
- **THEN** `check_prerequisites` SHALL log no warning

### Requirement: Platform-conditional dependencies
macOS-only dependencies (`alerter_rs`, `objc2`, `objc2-foundation`, `objc2-app-kit`, `accessibility-sys`, `core-foundation`) SHALL be gated under `[target.'cfg(target_os = "macos")'.dependencies]`. Linux-only dependencies (`notify-rust`) SHALL be gated under `[target.'cfg(target_os = "linux")'.dependencies]`.

#### Scenario: Linux build excludes macOS dependencies
- **WHEN** the project is compiled for Linux
- **THEN** `alerter_rs`, `objc2`, `objc2-foundation`, `objc2-app-kit`, `accessibility-sys`, and `core-foundation` SHALL NOT be compiled or linked

#### Scenario: macOS build excludes Linux dependencies
- **WHEN** the project is compiled for macOS
- **THEN** `notify-rust` SHALL NOT be compiled or linked

### Requirement: NoopPlatform for tests and unsupported platforms
The system SHALL provide a `NoopPlatform` implementation that is available on all platforms (not behind `#[cfg]` gates). `NoopPlatform` SHALL implement all `Platform` methods as no-ops: `send_notification` does nothing, `run_poll_loop` returns immediately, `navigate_to_pane` returns `Ok(())`, `should_suppress_notification` returns `false`, `check_prerequisites` does nothing.

#### Scenario: NoopPlatform in tests
- **WHEN** a test constructs `State` with `NoopPlatform`
- **THEN** all platform operations SHALL succeed silently without side effects

### Requirement: Cross-platform tmux utilities
`focus_tmux_pane`, `is_pane_focused`, `validate_pane_id`, `resolve_tmux_context`, `build_pane_pid_map`, and `CommandRunner` SHALL remain in `tmux.rs` as cross-platform utilities. Platform implementations SHALL use these functions internally. The `NativeAppActivator` trait and all its implementations SHALL be removed from `tmux.rs`.

#### Scenario: tmux.rs contains no OS-specific code
- **WHEN** the refactoring is complete
- **THEN** `tmux.rs` SHALL contain only cross-platform tmux operations and the `CommandRunner` trait, with no macOS or Linux-specific imports or logic
