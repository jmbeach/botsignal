## 1. Settings & Configuration

- [x] 1.1 Add `sound: Option<String>` and `sound_overrides: Option<HashMap<String, String>>` fields to `Settings` struct in `src/settings.rs`
- [x] 1.2 Add `get_sound_for_type()` function that resolves sound using precedence: per-type override → `BOTSIGNAL_SOUND` env var → config default → None
- [ ] 1.3 Add startup validation: log warning if a configured sound file path doesn't exist

## 2. Platform Trait & Implementations

- [x] 2.1 Add `sound: Option<&str>` parameter to `Platform::send_notification()` in `src/platform/mod.rs`
- [x] 2.2 Update `NoopPlatform::send_notification()` to accept and ignore the new parameter
- [x] 2.3 Update `MacPlatform::send_notification()` to call `alerter.sound()` when sound is provided (pass "none" to suppress, sound name or path otherwise)
- [x] 2.4 Update `LinuxPlatform::send_notification()` to set `sound-name` hint for named sounds and `sound-file` hint for absolute paths; suppress sound for "none"

## 3. Notification Dispatch

- [x] 3.1 Update the `/notify` route handler in `src/routes.rs` to resolve the sound value from settings using the notification type, then pass it to `platform.send_notification()`
- [x] 3.2 Update any CLI-based notification path in `src/main.rs` to also resolve and pass sound (N/A: CLI POSTs to /notify, does not call send_notification directly)

## 4. Tests

- [x] 4.1 Add unit tests for `get_sound_for_type()` covering: default only, per-type override, env var override, no config, and "none" value
- [x] 4.2 Add integration test verifying the notify route passes the resolved sound to the platform
- [x] 4.3 Verify existing notification tests still pass with the updated `send_notification()` signature (304/304 pass)
