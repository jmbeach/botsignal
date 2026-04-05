## ADDED Requirements

### Requirement: Default sound configuration
The system SHALL support a `sound` key in `settings.toml` that configures the default notification sound. Valid values SHALL be:
- `"none"` — silent notification (no sound)
- `"default"` — platform default notification sound
- A platform-native sound name (e.g., `"Ping"` on macOS, `"message-new-instant"` on Linux)
- An absolute file path to a custom sound file

When no `sound` key is present, the system SHALL NOT pass a sound parameter to the platform, allowing platform-native default behavior.

#### Scenario: Sound set to a named sound
- **WHEN** `settings.toml` contains `sound = "Ping"`
- **THEN** all notifications SHALL play the "Ping" sound via the platform notification API

#### Scenario: Sound set to none
- **WHEN** `settings.toml` contains `sound = "none"`
- **THEN** all notifications SHALL be sent silently with no sound

#### Scenario: Sound set to default
- **WHEN** `settings.toml` contains `sound = "default"`
- **THEN** all notifications SHALL play the platform default notification sound

#### Scenario: Sound set to a file path
- **WHEN** `settings.toml` contains `sound = "/path/to/alert.aiff"`
- **THEN** all notifications SHALL use the specified file as the notification sound

#### Scenario: No sound configured
- **WHEN** `settings.toml` does not contain a `sound` key
- **THEN** the system SHALL not pass a sound parameter, deferring to platform default behavior

### Requirement: Per-type sound overrides
The system SHALL support a `[sound_overrides]` table in `settings.toml` where keys are notification type names and values are sound specifications (same format as the default `sound` key).

#### Scenario: Override for stop notifications
- **WHEN** `settings.toml` contains `[sound_overrides]` with `stop = "Hero"`
- **AND** a notification with `notification_type = "stop"` is sent
- **THEN** the notification SHALL play the "Hero" sound instead of the default

#### Scenario: No override for notification type
- **WHEN** `settings.toml` contains `[sound_overrides]` but no key matching the notification type
- **THEN** the notification SHALL use the default sound configuration

### Requirement: Environment variable override
The system SHALL support a `BOTSIGNAL_SOUND` environment variable that overrides the `sound` key in `settings.toml` but is itself overridden by per-type `sound_overrides`.

#### Scenario: Environment variable set
- **WHEN** `BOTSIGNAL_SOUND` is set to `"Glass"`
- **AND** no per-type override matches
- **THEN** the notification SHALL play the "Glass" sound

#### Scenario: Per-type override takes precedence over env var
- **WHEN** `BOTSIGNAL_SOUND` is set to `"Glass"`
- **AND** `[sound_overrides]` contains `stop = "Hero"`
- **AND** a `stop` notification is sent
- **THEN** the notification SHALL play the "Hero" sound

### Requirement: Sound passed to platform
The `Platform::send_notification()` method SHALL accept an optional sound parameter. Each platform implementation SHALL handle the sound value as follows:
- **macOS**: Pass to `alerter_rs::Alerter::sound()` method
- **Linux**: Set as `sound-name` hint on `notify-rust::Notification`, or `sound-file` hint for absolute paths
- **NoOp/other**: Ignore the parameter

#### Scenario: macOS notification with sound
- **WHEN** `send_notification()` is called with `sound = Some("Ping")` on macOS
- **THEN** the alerter notification SHALL include `sound("Ping")`

#### Scenario: Linux notification with sound name
- **WHEN** `send_notification()` is called with `sound = Some("message-new-instant")` on Linux
- **THEN** the D-Bus notification SHALL include the `sound-name` hint

#### Scenario: Linux notification with sound file
- **WHEN** `send_notification()` is called with `sound = Some("/path/to/sound.ogg")` on Linux
- **THEN** the D-Bus notification SHALL include the `sound-file` hint

#### Scenario: Notification with no sound
- **WHEN** `send_notification()` is called with `sound = Some("none")`
- **THEN** the platform SHALL send the notification with sound explicitly suppressed

#### Scenario: Notification with sound unset
- **WHEN** `send_notification()` is called with `sound = None`
- **THEN** the platform SHALL send the notification without specifying sound (platform default behavior)
