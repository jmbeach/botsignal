## Why

When a Claude session triggers multiple notifications (e.g., rapid permission prompts or an idle prompt followed by task completion), the notification tray accumulates stale entries for the same session. This creates clutter and can lead users to click outdated notifications, causing confusion.

## What Changes

- Before sending a new notification for a session, dismiss/remove any existing pending notification for that same `session_id`
- The most recent notification for a session is always the one visible to the user
- Older notifications for the same session are cleaned up automatically

## Capabilities

### New Capabilities
- `notification-dedup`: Logic to track pending notifications by session ID and dismiss older ones when a new notification arrives for the same session

### Modified Capabilities
- `notifications`: The notification sending flow changes to incorporate deduplication before dispatching a new notification

## Impact

- **Code**: `src/models.rs` (PendingNotification tracking, NotificationPoller), `src/routes.rs` (notify endpoint)
- **APIs**: No external API changes; the `/notify` endpoint behavior is enhanced internally
- **Dependencies**: No new dependencies
