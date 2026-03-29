## Why

Claudewatch is currently macOS-only — notifications use `alerter_rs` (a macOS-specific binary) and terminal focusing relies on macOS Accessibility APIs, NSWorkspace, and CoreGraphics. Linux users cannot use claudewatch at all. Introducing a unified `Platform` trait for all OS-specific behavior will make the codebase cross-platform, starting with Linux support (Windows can follow later based on demand).

## What Changes

- Introduce a `Platform` trait that owns all OS-specific behavior: notifications, click-to-focus polling, terminal activation, navigation, and notification suppression
- Replace `Notifier` trait, `NativeAppActivator` trait, and the poller loop with a single `Platform` abstraction
- macOS: `MacPlatform` using `alerter_rs` for notifications, NSWorkspace/Accessibility/CoreGraphics for window management
- Linux: `LinuxPlatform` using `notify-rust` for D-Bus notifications, `xdotool` (X11) for window activation via WM_CLASS matching
- Remove `command_runner`, `pending_list`, `app_activator`, and `notifier` from `State` — replaced by a single `platform` field
- Gate macOS-only dependencies behind `#[cfg(target_os = "macos")]`
- Gate Linux-specific dependencies behind `#[cfg(target_os = "linux")]`
- Provide `NoopPlatform` for unsupported platforms and testing

## Capabilities

### New Capabilities
- `platform-strategy`: Unified OS-aware `Platform` trait that encapsulates notification dispatch, click-to-focus polling, terminal activation, pane navigation, and notification suppression — with macOS, Linux, and no-op implementations

### Modified Capabilities
- `notifications`: Notification sending and dedup now delegate to `Platform::send_notification()` instead of directly using alerter_rs and external pending list management
- `session-navigate`: Terminal activation and pane focusing now delegate to `Platform::navigate_to_pane()` instead of directly using macOS APIs

## Impact

- **Cargo.toml**: Platform-conditional dependencies via `[target.'cfg(...)'.dependencies]`
- **src/platform/mod.rs**: `Platform` trait definition, `NoopPlatform`, `#[cfg]` re-exports
- **src/platform/macos.rs**: `MacPlatform` — absorbs `MacNotifier` from models.rs, all macOS activation/focus code from tmux.rs
- **src/platform/linux.rs**: `LinuxPlatform` — notify-rust notifications, xdotool activation
- **src/models.rs**: `Notifier` trait deleted, `PendingNotification`/`PendingList`/`NotificationPoller` removed (internal to MacPlatform), `State` simplified
- **src/tmux.rs**: `NativeAppActivator` trait and impls deleted, macOS-specific functions extracted; becomes a clean cross-platform tmux utility module
- **src/routes.rs**: Notify and navigate handlers use `platform` instead of `notifier`/`app_activator`/`command_runner`
- **Dependencies added**: `notify-rust` (Linux only)
- **Dependencies gated**: `alerter_rs`, `objc2`, `objc2-app-kit`, `accessibility-sys`, `core-foundation` (macOS only)
- **Validation**: Must verify on Ubuntu before merging
