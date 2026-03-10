## 1. Core Deduplication Logic

- [ ] 1.1 Add `session_id` field to `PendingNotification` struct in `src/models.rs`
- [ ] 1.2 Add helper method to remove pending notifications by `session_id` from the pending list (drain matching entries from the `Vec`)
- [ ] 1.3 In the notify route handler (`src/routes.rs`), call the removal helper to dismiss any existing pending notification for the same `session_id` before sending the new one

## 2. Tests

- [ ] 2.1 Add unit test: second notification for same session replaces the first in the pending list
- [ ] 2.2 Add unit test: notification for a different session does not affect existing pending notifications
- [ ] 2.3 Add unit test: rapid successive notifications for same session leave only the most recent one pending
