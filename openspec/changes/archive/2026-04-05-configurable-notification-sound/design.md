## Context

Botsignal sends desktop notifications on macOS (via `alerter_rs`) and Linux (via `notify-rust`). Neither platform implementation currently passes a sound parameter. Both underlying libraries support sound natively:

- **macOS**: `alerter_rs::Alerter` has a `.sound()` method accepting macOS system sound names (e.g., "default", "Ping", "Glass", "Hero")
- **Linux**: `notify-rust` supports the `sound-name` hint per the freedesktop notification spec (e.g., "message-new-instant", "dialog-warning")

The settings system (`settings.toml`) currently supports `terminal`, `port`, `api_key`, and `bind`. Sound configuration will be added as a new top-level key with optional per-type overrides via a TOML table.

## Goals / Non-Goals

**Goals:**
- Let users configure a default notification sound via `settings.toml`
- Support platform-native sound names (macOS system sounds, freedesktop sound names)
- Support custom sound file paths
- Allow disabling sound entirely (`sound = "none"`)
- Allow per-notification-type sound overrides
- Expose sound config via `BOTSIGNAL_SOUND` environment variable for the default

**Non-Goals:**
- Bundling custom sound files with the binary
- Adding a sound picker UI or interactive configuration
- Playing sounds independently of the notification (no standalone audio playback engine)
- Windows sound support (no-op platform stays as-is)

## Decisions

### 1. Sound configuration in settings.toml

**Decision**: Add `sound` as a top-level string key for the default, and `[sound_overrides]` as a TOML table for per-type overrides.

```toml
# Default sound for all notifications
sound = "default"

# Per-type overrides (optional)
[sound_overrides]
stop = "Hero"
permission_prompt = "Ping"
```

**Rationale**: This matches the existing flat config style. A nested `[sound]` table was considered but adds complexity for the common case (just setting one sound). The `sound_overrides` table is optional and only needed by power users.

**Alternatives considered**:
- Single `[notification]` table with `sound` and `sounds` sub-keys — more structured but breaks the existing flat pattern
- Per-notification-type config only — too verbose for users who just want one sound

### 2. Sound value semantics

**Decision**: The `sound` value is interpreted as:
- `"none"` — no sound (silent notification)
- `"default"` — platform default notification sound
- A bare name (e.g., `"Ping"`) — platform-native sound name
- An absolute path (e.g., `"/path/to/sound.aiff"`) — custom sound file

**Rationale**: This is a single string field that covers all use cases without needing a type discriminator. `alerter_rs` already accepts sound names and file paths in the same parameter. `notify-rust` uses the `sound-name` hint for named sounds and `sound-file` hint for paths.

### 3. Passing sound to Platform trait

**Decision**: Add a `sound: Option<&str>` parameter to `Platform::send_notification()`.

**Rationale**: This is the simplest change. Wrapping it in a struct or adding a config reference was considered, but a single optional parameter minimizes disruption. The caller (route handler) resolves the correct sound from settings + notification_type before calling the platform.

### 4. Sound resolution order

**Decision**: The sound for a notification is resolved as:
1. Per-type override in `sound_overrides` table (if notification_type matches a key)
2. `BOTSIGNAL_SOUND` environment variable
3. `sound` key in `settings.toml`
4. No sound parameter passed (platform decides — typically system default)

**Rationale**: Follows the same precedence pattern as `terminal` and `bind` settings. Environment variable sits between per-type override and config file default.

## Risks / Trade-offs

- **[Platform divergence]** macOS and Linux have different sound name conventions → Mitigation: Document platform-specific names; users choose names appropriate for their OS. Invalid names are silently ignored by both libraries.
- **[Custom file validation]** Invalid sound file paths will silently fail → Mitigation: Log a warning at daemon startup if a configured path doesn't exist.
- **[Breaking trait change]** Adding a parameter to `send_notification()` is a breaking change to the Platform trait → Mitigation: All implementations are internal; update all three (macOS, Linux, NoOp) in one commit.
