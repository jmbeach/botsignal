---
parent: high-level-design
prefix: CFG
---

# Settings — EARS Specs

## Config file location

- [x] **CFG-001**: When resolving the config file path and the `BOTSIGNAL_CONFIG` environment variable is set to a non-empty value, the system shall use that value as the config file path without checking that the file exists.
- [x] **CFG-002**: When resolving the config file path and `BOTSIGNAL_CONFIG` is unset or empty, the system shall use `~/.config/botsignal/settings.toml` if and only if a file already exists at that path.
- [x] **CFG-003**: When resolving the config file path and neither `BOTSIGNAL_CONFIG` nor an existing `~/.config/botsignal/settings.toml` applies, the system shall use `<platform config dir>/botsignal/settings.toml`, falling back to `./botsignal/settings.toml` when no platform config directory can be determined.
- [ ] **CFG-004**: When resolving the config file path on a machine with no existing config file, the system shall resolve to `~/.config/botsignal/settings.toml` — the location documented in the README — rather than to the platform config directory.

## Settings schema

- [x] **CFG-005**: The settings file shall accept the keys `terminal` (string), `port` (integer), `api_key` (string), `bind` (string), `sound` (string), and `sound_overrides` (table of notification-type name to sound value), each of which shall be optional.
- [x] **CFG-006**: When the settings file omits the `terminal` key, the system shall use the value `"Terminal"` for it.
- [x] **CFG-007**: When the settings file contains keys the system does not recognize, the system shall parse the file successfully and ignore those keys.

## Loading

- [x] **CFG-008**: When the config file does not exist, `load_settings` shall return default settings without emitting a warning.
- [x] **CFG-009**: If the config file exists but cannot be read, then `load_settings` shall print a warning naming the path to stderr and return default settings.
- [x] **CFG-010**: If the config file contains malformed TOML, then `load_settings` shall print a warning naming the path to stderr and return default settings, discarding every key in the file including any valid ones.
- [x] **CFG-011**: The system shall re-read and re-parse the config file on each precedence resolution, so that edits to the file take effect without restarting the daemon.

## Bind address resolution

- [x] **CFG-012**: When resolving the bind address, the system shall use the first available of: the caller-supplied override argument, the `BOTSIGNAL_BIND` environment variable, the `bind` key in the config file, and the default `"127.0.0.1"`.
- [x] **CFG-013**: While the caller-supplied bind override or `BOTSIGNAL_BIND` is set to an empty string, bind address resolution shall treat it as absent and continue to the next source.

## Terminal app resolution

- [x] **CFG-014**: When resolving the terminal app name, the system shall use the first available of: the auto-detected terminal passed by the caller, the `BOTSIGNAL_TERMINAL` environment variable, the `terminal` key in the config file, and the default `"Terminal"`.
- [x] **CFG-015**: When terminal app resolution receives an auto-detected terminal name, the system shall prefer it over both `BOTSIGNAL_TERMINAL` and the config file's `terminal` key.
- [x] **CFG-016**: While the auto-detected terminal argument or `BOTSIGNAL_TERMINAL` is an empty string, terminal app resolution shall treat it as absent and continue to the next source.

## Notification sound resolution

- [x] **CFG-017**: When resolving the sound for a notification whose type matches a key in the config file's `[sound_overrides]` table, the system shall use that override's value.
- [x] **CFG-018**: When resolving the sound for a notification with no matching `[sound_overrides]` entry and a non-empty `BOTSIGNAL_SOUND` environment variable, the system shall use the environment variable's value.
- [x] **CFG-019**: When resolving the sound for a notification with no matching `[sound_overrides]` entry and no non-empty `BOTSIGNAL_SOUND`, the system shall use the config file's `sound` key.
- [x] **CFG-020**: When resolving the sound for a notification and no override, environment variable, or `sound` key applies, the system shall resolve to no sound, so that no sound parameter is passed to the platform.
- [x] **CFG-021**: When resolving the sound for a notification whose type matches a `[sound_overrides]` entry while `BOTSIGNAL_SOUND` is also set, the system shall use the per-type override in preference to the environment variable.

## Port resolution

- [x] **CFG-022**: When resolving the daemon port and `BOTSIGNAL_PORT` holds a valid port number, the system shall use it in preference to the config file and the default.
- [x] **CFG-023**: If `BOTSIGNAL_PORT` is set to a value that is not a valid port number, then the system shall print a warning to stderr and use the default port `3456` without consulting the config file.
- [x] **CFG-024**: When resolving the daemon port and `BOTSIGNAL_PORT` is unset, the system shall use the config file's `port` key, or the default `3456` when that key is absent.
