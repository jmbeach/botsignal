## ADDED Requirements

### Requirement: Stale session detection
The state poller SHALL detect sessions whose transcript file has not been modified for longer than the configured staleness threshold. When a session's current state is `active` and the transcript file's modification time is older than the staleness threshold relative to the current time, the state poller SHALL transition the session's state to `idle` and emit a `StateChanged` broadcast event.

#### Scenario: Active session becomes idle after staleness threshold
- **WHEN** the state poller evaluates a session with `current_state` of `active`
- **AND** the transcript file's modification time is more than `stale_session_timeout_secs` seconds ago
- **THEN** the session's `current_state` SHALL be updated to `idle`
- **AND** a `StateChanged` broadcast event SHALL be emitted

#### Scenario: Non-active session is not affected by staleness check
- **WHEN** the state poller evaluates a session with `current_state` of `idle`, `waiting_for_user`, or `waiting_for_permission`
- **AND** the transcript file's modification time is more than `stale_session_timeout_secs` seconds ago
- **THEN** the session's `current_state` SHALL NOT be changed by the staleness check

#### Scenario: Active session within staleness threshold is not changed
- **WHEN** the state poller evaluates a session with `current_state` of `active`
- **AND** the transcript file's modification time is within `stale_session_timeout_secs` seconds of the current time
- **THEN** the session's `current_state` SHALL remain `active`

### Requirement: Staleness threshold configuration
The staleness threshold SHALL be configurable via the `stale_session_timeout_secs` field in `settings.toml`. The default value SHALL be 300 (5 minutes). A value of 0 SHALL disable stale session detection.

#### Scenario: Default staleness threshold
- **WHEN** `stale_session_timeout_secs` is not set in `settings.toml`
- **THEN** the staleness threshold SHALL default to 300 seconds

#### Scenario: Custom staleness threshold
- **WHEN** `stale_session_timeout_secs` is set to 600 in `settings.toml`
- **THEN** sessions SHALL only be marked stale after 600 seconds of transcript inactivity

#### Scenario: Disabled staleness detection
- **WHEN** `stale_session_timeout_secs` is set to 0 in `settings.toml`
- **THEN** the stale session detection SHALL be disabled and no sessions SHALL be marked idle due to staleness
