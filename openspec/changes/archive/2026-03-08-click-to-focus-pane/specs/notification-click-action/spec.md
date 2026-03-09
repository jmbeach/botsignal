## ADDED Requirements

### Requirement: Focus tmux pane on notification click
The system SHALL focus the originating tmux pane when the user clicks a desktop notification, provided a `tmux_pane` is associated with the notification.

#### Scenario: Click notification with tmux pane
- **WHEN** a notification is sent with a `tmux_pane` and the user clicks the notification
- **THEN** the system activates the configured terminal application and executes tmux commands to select the window and pane corresponding to the `tmux_pane` ID

#### Scenario: Click notification without tmux pane
- **WHEN** a notification is sent without a `tmux_pane` and the user clicks the notification
- **THEN** the system activates the configured terminal application (brings it to the foreground)

#### Scenario: Tmux pane no longer exists at click time
- **WHEN** a notification click triggers a tmux focus command but the pane has been closed
- **THEN** the terminal application is still activated but the tmux command fails silently (best-effort behavior)

#### Scenario: Notification dismissed or timed out
- **WHEN** a notification is closed or times out without being clicked
- **THEN** no focus action is performed

### Requirement: Build tmux focus command
The system SHALL provide a function that executes tmux commands to focus a given pane.

#### Scenario: Focus a valid pane
- **WHEN** `focus_tmux_pane` is called with pane ID `%42`
- **THEN** it runs `tmux select-window -t %42` and `tmux select-pane -t %42`

### Requirement: Configurable terminal application
The system SHALL determine which terminal application to activate using the following precedence: `CLAUDEWATCH_TERMINAL` environment variable, then `terminal` key in `~/.config/claudewatch/settings.toml`, then the default value `Terminal`.

#### Scenario: Custom terminal via env var
- **WHEN** `CLAUDEWATCH_TERMINAL=Ghostty` is set and a notification is clicked
- **THEN** the system runs `open -a Ghostty` to activate Ghostty

#### Scenario: Custom terminal via config file
- **WHEN** `CLAUDEWATCH_TERMINAL` is not set and `~/.config/claudewatch/settings.toml` contains `terminal = "iTerm2"` and a notification is clicked
- **THEN** the system runs `open -a iTerm2` to activate iTerm2

#### Scenario: Env var overrides config file
- **WHEN** `CLAUDEWATCH_TERMINAL=Ghostty` is set and `~/.config/claudewatch/settings.toml` contains `terminal = "iTerm2"` and a notification is clicked
- **THEN** the system runs `open -a Ghostty` (env var takes precedence)

#### Scenario: Default terminal
- **WHEN** `CLAUDEWATCH_TERMINAL` is not set and no config file exists and a notification is clicked
- **THEN** the system runs `open -a Terminal` to activate Terminal.app

#### Scenario: Config file missing or malformed
- **WHEN** `~/.config/claudewatch/settings.toml` does not exist or cannot be parsed
- **THEN** the system falls back to the default (`Terminal`) and logs a warning if the file exists but is malformed

### Requirement: Use alerter_rs for notifications
The system SHALL use `alerter_rs` to send macOS desktop notifications, replacing `mac-notification-sys`. Notifications SHALL be sent asynchronously via `send_async()`. A single polling thread SHALL manage all active notification handles, calling `try_wait()` in a loop to detect user interaction.

#### Scenario: Notification sent and clicked
- **WHEN** a notification is sent via `alerter_rs` and the user clicks the notification body
- **THEN** the `AlerterResponse` returns `activation_type: "@CONTENTCLICKED"` and the system executes the focus action

#### Scenario: Notification sent and dismissed
- **WHEN** a notification is sent via `alerter_rs` and the user dismisses it
- **THEN** the `AlerterResponse` returns `activation_type: "@CLOSED"` and no focus action is taken
