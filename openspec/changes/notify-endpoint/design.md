## Context

Claudewatch is a Rust daemon (axum/tokio) that tracks Claude Code sessions via HTTP endpoints on localhost. It currently supports `session-add`, `session-remove`, and `status` endpoints. Claude Code has a Notification hook that fires JSON to stdin when events like permission prompts or idle prompts occur. There is no mechanism to surface these to the user outside the terminal.

The daemon runs on macOS, and users typically run multiple Claude Code instances inside tmux panes.

## Goals / Non-Goals

**Goals:**
- Deliver macOS Notification Center alerts when Claude Code fires a Notification hook
- Include tmux session name and window name in the notification so users know which Claude instance needs attention
- Follow the existing CLI-to-daemon pattern: CLI command reads stdin, posts to daemon endpoint
- Keep it simple and stateless (fire-and-forget notifications, no storage)

**Non-Goals:**
- Notification history or persistence
- Cross-platform notification support (Linux, Windows) — macOS only for now
- Custom notification sounds or actions
- Notification grouping or deduplication

## Decisions

### 1. Notification delivery: `mac-notification-sys` crate

Use the `mac-notification-sys` crate to send notifications via macOS Notification Center.

**Why over alternatives:**
- `notify-rust` requires D-Bus on Linux and has limited macOS support
- `mac-notification-sys` is purpose-built for macOS, supports title/subtitle/body, and is lightweight

**Bundled app concern:** `mac-notification-sys` uses `NSUserNotification` or the newer `UNUserNotificationCenter`. For notifications to appear reliably, the binary needs a bundle identifier. We'll address this by setting `CFBundleIdentifier` via the crate's API or by shipping an `Info.plist` alongside the binary. If this proves insufficient, we can wrap the binary in a minimal `.app` bundle as a follow-up.

### 2. TMUX context enrichment: pane ID passed via CLI, resolved on-demand in the daemon

The CLI receives the tmux pane ID as a command-line argument (e.g., `claudewatch notify $TMUX_PANE`), matching the existing pattern used by `session-add`. The CLI includes the `tmux_pane` in the `/notify` request body. The daemon then resolves the tmux session name and window name on-demand:

1. Takes the `tmux_pane` from the request (if present)
2. Runs a single `tmux display-message -p -t <pane_id> "#{session_name} #{window_name}"` call and parses both values into a `TmuxContext` struct
3. Includes the resolved names in the notification subtitle

**Why pass pane ID from CLI, resolve names in daemon:**
- Follows the exact same hook wiring pattern as `session-add` (`claudewatch notify $TMUX_PANE`)
- Always gets the current tmux session/window name, even if the user renamed things
- No session state lookup required — the pane ID comes directly from the request

**Why on-demand over a background polling thread:**
- No polling interval to tune (too fast = wasted CPU, too slow = stale data)
- No cache staleness or thread synchronization complexity
- ~50ms overhead per notification is negligible for user-visible alerts
- Notifications are infrequent events, not a hot path

If no `tmux_pane` is provided or tmux is unavailable, the notification simply omits the subtitle.

### 3. Notification content format

The macOS notification will display:
- **Title**: The hook's `title` field (e.g., "Permission needed")
- **Subtitle**: Tmux context if available (e.g., "myproject [main]") — format: `{session_name} [{window_name}]`
- **Body**: The hook's `message` field (e.g., "Claude needs your permission to use Bash")

### 4. Endpoint is fire-and-forget

The `/notify` endpoint sends the notification synchronously and returns 200. No notification storage. If the notification fails to send, return 500 with an error message. This keeps the implementation minimal and aligns with the daemon's stateless approach for this feature.

### 5. Hook payload model: `NotifyRequest` struct

The Notification hook sends different fields than SessionStart/SessionEnd. We'll create a dedicated `NotifyRequest` struct for the HTTP endpoint with fields from the hook's stdin (`session_id`, `message`, `title`, `notification_type`) plus an optional `tmux_pane` field added by the CLI from its command-line argument. The CLI reads the hook JSON, adds `tmux_pane` if provided, and posts the combined payload.

## Risks / Trade-offs

- **macOS notification permissions** — The binary may not show notifications without a bundle identifier. **Mitigation:** Try `mac-notification-sys` first; if it doesn't work, bundle as a `.app` as a follow-up.
- **tmux not available** — If the user isn't using tmux, tmux fields will be `None` and the notification just omits the subtitle context. No breakage.
- **Notification flood** — Rapid hook events could spam notifications. **Mitigation:** Acceptable for v1. Rate limiting can be added later if needed.
- **Daemon not running** — If the daemon isn't running, the CLI `notify` command will print an error to stderr and exit non-zero, same as `session-add`/`session-remove`. Claude Code will continue normally.
