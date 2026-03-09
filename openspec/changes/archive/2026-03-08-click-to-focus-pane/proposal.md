## Why

When claudewatch sends a macOS notification (e.g. permission prompt, task finished), clicking the notification does nothing useful. Users must manually find the correct terminal window or tmux pane to respond. Since claudewatch already tracks the `tmux_pane` for each session, clicking a notification should focus that pane automatically. For users not running tmux, clicking should bring the terminal application to the foreground.

## What Changes

- When sending a macOS notification, attach an action that focuses the originating tmux pane on click
- Add a helper command or mechanism to select a tmux pane by its pane ID (switch to the correct session, window, and pane)
- The notification's "click" action will invoke `tmux select-window` and `tmux select-pane` (and `tmux switch-client` if needed) to bring the user to the right pane
- For non-tmux users (no `tmux_pane` available), clicking the notification should activate the Terminal application

## Capabilities

### New Capabilities
- `notification-click-action`: Handle macOS notification click events by focusing the originating tmux pane, or activating the terminal app for non-tmux users

### Modified Capabilities
- `notifications`: The notification sending mechanism needs to support click actions that trigger tmux pane focus

## Impact

- `src/models.rs`: `Notifier` trait may need to accept pane context or return action info
- `src/tmux.rs`: Add a function to focus/select a specific tmux pane
- `src/routes.rs`: The `/notify` handler already resolves tmux context; needs to pass it to the notification action
- Dependencies: Replace `mac-notification-sys` with `alerter_rs` (embeds the alerter binary at build time, supports click detection via `@CONTENTCLICKED` response)
- Configuration: Add `CLAUDEWATCH_TERMINAL` env var so users can specify their terminal app (e.g. `Ghostty`, `iTerm2`); defaults to `Terminal`. Also support a config file at `~/.config/claudewatch/settings.toml` (env var takes precedence)
