## Why

Botsignal currently sends visual notifications (macOS Notification Center, Linux D-Bus) but has no control over notification sounds. Users cannot customize which sound plays, disable sound entirely, or use different sounds for different notification types (e.g., task completion vs. permission prompt). This limits the ability to distinguish botsignal alerts from other app notifications without looking at the screen.

## What Changes

- Add a `sound` setting to `settings.toml` that lets users configure which notification sound to play (or disable sound)
- Support platform-native sound names (macOS system sounds, Linux freedesktop sound names)
- Support custom sound file paths for users who want their own audio
- Allow per-notification-type sound overrides (e.g., different sounds for `stop` vs `permission_prompt`)
- Pass sound configuration through to platform notification implementations

## Capabilities

### New Capabilities
- `notification-sound`: Configurable sound selection for notifications, including platform-native sounds, custom sound files, per-type overrides, and the ability to disable sound

### Modified Capabilities
- `notifications`: Add sound parameter to notification delivery flow

## Impact

- **Config**: `Settings` struct gains sound-related fields; `settings.toml` schema expands
- **Platform trait**: `send_notification()` signature or context needs sound info
- **macOS**: `alerter_rs` supports sound parameter — wire it through
- **Linux**: `notify-rust` supports sound hints — wire it through
- **Dependencies**: No new crate dependencies expected (both `alerter_rs` and `notify-rust` already support sound)
- **API**: `/notify` endpoint may optionally accept sound override
