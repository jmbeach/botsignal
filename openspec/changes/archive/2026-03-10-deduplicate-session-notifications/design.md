## Context

Claudewatch sends macOS notifications via `alerter_rs` when Claude sessions emit hook events (permission prompts, idle prompts, task completion, etc.). Pending notifications are tracked in a `Vec<PendingNotification>` within shared `State`, and a polling thread monitors their handles for user interaction (click or dismiss).

Currently, if a session triggers multiple notifications in sequence, all of them remain in the pending list and the notification tray. Users see stale notifications that no longer reflect the session's current state.

## Goals / Non-Goals

**Goals:**
- When a new notification arrives for a session that already has a pending notification, dismiss the older one before sending the new one
- Keep the pending notification list clean — at most one notification per session

**Non-Goals:**
- Notification history or logging of dismissed notifications
- Batching or aggregating multiple notifications into one
- Changes to the external `/notify` API contract

## Decisions

### 1. Dismiss-then-send in the notify route handler

**Decision**: Before sending a new notification, the notify route handler will remove any existing pending notification for the same `session_id` from the pending list.

**Rationale**: This is the simplest insertion point — all notifications flow through the `/notify` route. By handling dedup at the entry point, the polling thread and notifier remain unchanged.

**Alternative considered**: Having the polling thread detect duplicates. Rejected because the polling thread runs asynchronously and there'd be a window where both notifications are visible.

### 2. Use `alerter_rs` handle to close old notifications

**Decision**: Call the existing notification handle's close/drop mechanism to dismiss the old macOS notification before sending the new one. Since `alerter_rs::NotificationHandle` kills the alerter process on drop, removing the `PendingNotification` from the list will cause the handle to be dropped, which dismisses the notification.

**Rationale**: Leverages existing behavior of the `NotificationHandle` — dropping it kills the underlying alerter process, which removes the notification from the notification center.

### 3. Index pending notifications by session_id

**Decision**: Add a helper method to find and remove pending notifications by `session_id` from the pending list, or switch the pending list to a `HashMap<String, PendingNotification>` keyed by session ID.

**Rationale**: A `HashMap` makes lookup O(1) and naturally enforces at-most-one-per-session. However, the current `Vec` is used with index-based removal in the polling thread. A helper method on the `Vec` is simpler and less disruptive.

**Decision**: Use a helper method that drains matching entries from the `Vec` (by `session_id`), rather than restructuring to a `HashMap`.

## Risks / Trade-offs

- **[Race condition]** → The pending list is behind a `Mutex`, so removal + insertion is atomic within a single lock acquisition. The polling thread will not see the old notification after removal.
- **[Notification flash]** → The old notification may briefly appear before being dismissed. This is acceptable — the replacement happens quickly and is better than stale notifications accumulating.
- **[Lost click events]** → If a user clicks an old notification in the instant before it's dismissed, the click may be lost. This is a negligible edge case and the new notification provides the correct click target.
