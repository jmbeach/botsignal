## MODIFIED Requirements

### Requirement: Suppress notification when source pane is focused
The system SHALL skip sending a desktop notification when the notification's source tmux pane is fully focused (session attached, window active, pane active) AND the terminal application is the frontmost macOS application AND at least one terminal window is visible on the user's current desktop/Space. The system SHALL log suppressed notifications at info level.

#### Scenario: Source pane is fully focused and terminal is frontmost on same desktop
- **WHEN** a notification is triggered for a session whose `tmux_pane` is fully focused
- **AND** the terminal application is the frontmost macOS application
- **AND** the terminal has a window visible on the current desktop/Space
- **THEN** the system SHALL NOT send a desktop notification
- **AND** the system SHALL log the suppression at info level

#### Scenario: Source pane is fully focused but terminal is on a different desktop/Space
- **WHEN** a notification is triggered for a session whose `tmux_pane` is fully focused
- **AND** the terminal application process is reported as frontmost
- **AND** no terminal window is visible on the user's current desktop/Space
- **THEN** the system SHALL send the desktop notification normally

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
The system SHALL skip sending a desktop notification for sessions without a `tmux_pane` when the terminal application is the frontmost macOS application AND the terminal has exactly one window AND that window is visible on the user's current desktop/Space.

#### Scenario: Non-tmux session with frontmost terminal and single window on same desktop
- **WHEN** a notification is triggered for a session with no `tmux_pane`
- **AND** the terminal application is the frontmost macOS application
- **AND** the terminal application has exactly one window
- **AND** that window is visible on the current desktop/Space
- **THEN** the system SHALL NOT send a desktop notification

#### Scenario: Non-tmux session with terminal on different desktop/Space
- **WHEN** a notification is triggered for a session with no `tmux_pane`
- **AND** the terminal application process is reported as frontmost
- **AND** no terminal window is visible on the user's current desktop/Space
- **THEN** the system SHALL send the desktop notification normally

#### Scenario: Non-tmux session with frontmost terminal and multiple windows
- **WHEN** a notification is triggered for a session with no `tmux_pane`
- **AND** the terminal application is the frontmost macOS application
- **AND** the terminal application has more than one window
- **THEN** the system SHALL send the desktop notification normally

#### Scenario: Non-tmux session with terminal not frontmost
- **WHEN** a notification is triggered for a session with no `tmux_pane`
- **AND** the terminal application is NOT the frontmost macOS application
- **THEN** the system SHALL send the desktop notification normally

## ADDED Requirements

### Requirement: Log suppression decision inputs at debug level
The system SHALL log the following values at debug level during every suppression check: the frontmost application PID, the terminal application PID, whether the terminal has a window on the current desktop/Space, and the final suppress/allow decision.

#### Scenario: Debug logging on suppression check
- **WHEN** the system evaluates whether to suppress a notification
- **THEN** the system SHALL emit a debug-level log entry containing the frontmost PID, terminal PID, on-screen window visibility, and the resulting decision

