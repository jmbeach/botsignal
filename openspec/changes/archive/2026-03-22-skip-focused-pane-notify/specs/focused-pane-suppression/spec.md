## ADDED Requirements

### Requirement: Query tmux pane focus state
The system SHALL query tmux to determine whether a given pane is fully focused, using a single `tmux display-message -p -t <pane_id> "#{session_attached} #{window_active} #{pane_active}"` call. The pane is considered focused only when all three values are `1` (session attached, window is the active window, pane is the active pane). If the tmux command fails, the system SHALL treat the pane as not focused (fail-open).

#### Scenario: Pane is fully focused
- **WHEN** the system queries focus state for pane `%42`
- **AND** tmux returns `"1 1 1"` (session attached, window active, pane active)
- **THEN** the system SHALL report the pane as focused

#### Scenario: Pane is active but window is not
- **WHEN** the system queries focus state for pane `%42`
- **AND** tmux returns `"1 0 1"` (session attached, window NOT active, pane active)
- **THEN** the system SHALL report the pane as NOT focused

#### Scenario: Session is detached
- **WHEN** the system queries focus state for pane `%42`
- **AND** tmux returns `"0 1 1"` (session NOT attached)
- **THEN** the system SHALL report the pane as NOT focused

#### Scenario: tmux command fails
- **WHEN** the system queries focus state for a pane and the tmux command fails
- **THEN** the system SHALL treat the pane as NOT focused and proceed to send the notification

### Requirement: Count terminal windows via Accessibility API
The system SHALL provide a `window_count(pid: i32) -> usize` method on the `NativeAppActivator` trait that returns the number of windows for the application with the given PID, using the `kAXWindowsAttribute` Accessibility API.

#### Scenario: Terminal has one window
- **WHEN** `window_count` is called for a terminal app PID with one open window
- **THEN** the method SHALL return `1`

#### Scenario: Terminal has multiple windows
- **WHEN** `window_count` is called for a terminal app PID with three open windows
- **THEN** the method SHALL return `3`

#### Scenario: Accessibility API fails
- **WHEN** `window_count` is called and the AX API call fails
- **THEN** the method SHALL return `0` (fail-open: treated as unknown, notification will be sent)

### Requirement: Suppress notification when source pane is focused
The system SHALL skip sending a desktop notification when the notification's source tmux pane is fully focused (session attached, window active, pane active) AND the terminal application is the frontmost macOS application. The system SHALL log suppressed notifications at info level.

#### Scenario: Source pane is fully focused and terminal is frontmost
- **WHEN** a notification is triggered for a session whose `tmux_pane` is fully focused
- **AND** the terminal application is the frontmost macOS application
- **THEN** the system SHALL NOT send a desktop notification
- **AND** the system SHALL log the suppression at info level

#### Scenario: Source pane is active but window is not current
- **WHEN** a notification is triggered for a session whose `tmux_pane` is active in its window but the window is NOT the active window
- **THEN** the system SHALL send the desktop notification normally

#### Scenario: Source pane is fully focused but terminal is not frontmost
- **WHEN** a notification is triggered for a session whose `tmux_pane` is fully focused
- **AND** the terminal application is NOT the frontmost macOS application
- **THEN** the system SHALL send the desktop notification normally

#### Scenario: Source pane is not the active pane
- **WHEN** a notification is triggered for a session whose `tmux_pane` is NOT the active pane in its tmux window
- **THEN** the system SHALL send the desktop notification regardless of which app is frontmost

### Requirement: Suppress notification for non-tmux session when terminal is frontmost with single window
The system SHALL skip sending a desktop notification for sessions without a `tmux_pane` when the terminal application is the frontmost macOS application AND the terminal has exactly one window.

#### Scenario: Non-tmux session with frontmost terminal and single window
- **WHEN** a notification is triggered for a session with no `tmux_pane`
- **AND** the terminal application is the frontmost macOS application
- **AND** the terminal application has exactly one window
- **THEN** the system SHALL NOT send a desktop notification

#### Scenario: Non-tmux session with frontmost terminal and multiple windows
- **WHEN** a notification is triggered for a session with no `tmux_pane`
- **AND** the terminal application is the frontmost macOS application
- **AND** the terminal application has more than one window
- **THEN** the system SHALL send the desktop notification normally

#### Scenario: Non-tmux session with terminal not frontmost
- **WHEN** a notification is triggered for a session with no `tmux_pane`
- **AND** the terminal application is NOT the frontmost macOS application
- **THEN** the system SHALL send the desktop notification normally

### Requirement: Preserve state transitions when notification is suppressed
The system SHALL update session state (e.g., idle, waiting_for_user, waiting_for_permission) and dismiss existing pending notifications for the session even when the desktop notification is suppressed.

#### Scenario: State updates on suppressed notification
- **WHEN** a notification of type `stop` is suppressed because the pane is focused
- **THEN** the session state SHALL still transition to `idle`

#### Scenario: Deduplication on suppressed notification
- **WHEN** a notification is suppressed and there are pending notifications for the same session
- **THEN** the system SHALL still dismiss existing pending notifications for that session
- **AND** no new entry SHALL be added to the pending list

### Requirement: Skip focus actions in poller when pane is already focused
The system SHALL skip `activate_terminal()` and `focus_tmux_pane()` in the notification poller's click handler when the notification's pane is already fully focused and the terminal is frontmost. The same focus check (tmux three-flag query + frontmost PID) SHALL be used. Fail-open: if the check fails, perform the focus actions as normal.

#### Scenario: Notification clicked while already on correct pane
- **WHEN** a notification is clicked (`@CONTENTCLICKED`)
- **AND** the notification's pane is fully focused and terminal is frontmost
- **THEN** the system SHALL NOT call `activate_terminal()` or `focus_tmux_pane()`

#### Scenario: Notification clicked while on different pane
- **WHEN** a notification is clicked (`@CONTENTCLICKED`)
- **AND** the notification's pane is NOT the currently focused pane
- **THEN** the system SHALL call `activate_terminal()` and `focus_tmux_pane()` as normal
