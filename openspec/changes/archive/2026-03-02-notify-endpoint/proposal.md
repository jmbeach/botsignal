## Why

Claude Code fires Notification hooks when it needs user attention (permission prompts, idle prompts, auth events, elicitation dialogs), but claudewatch currently has no way to surface these to the user. Users running multiple Claude sessions in tmux need native macOS notifications so they can respond promptly without constantly checking each pane.

## What Changes

- Add a `POST /notify` endpoint to the daemon that receives notification hook payloads and triggers macOS Notification Center alerts
- Add a `claudewatch notify` CLI command that reads the Notification hook stdin JSON and posts it to `/notify`
- Enrich notifications with TMUX context (session name, window name) when the Claude Code instance is running inside tmux
- Bundle the daemon as a macOS app (or use a helper) so Notification Center permissions work correctly

## Capabilities

### New Capabilities
- `notify-endpoint`: HTTP endpoint that accepts notification payloads and sends macOS Notification Center alerts, enriched with tmux context
- `notify-cli`: CLI command that reads Claude Code Notification hook stdin and forwards to the daemon's `/notify` endpoint
- `notify-docs`: Documentation for the `/notify` endpoint, the `notify` CLI command, and the Notification hook configuration

### Modified Capabilities

## Impact

- **Code**: New route handler in `src/routes.rs`, new CLI subcommand in `src/main.rs`, new notification module for macOS integration, updates to `src/models.rs` for notification payload types
- **Dependencies**: Will need a macOS notification crate (e.g., `mac-notification-sys`) and possibly `objc`/`cocoa` crates if bundling as an app
- **System**: The daemon process needs Notification Center permission on macOS, which may require bundling as a `.app` or using a helper binary with an `Info.plist`
- **Hooks**: Users will configure a new Claude Code Notification hook pointing to `claudewatch notify`
