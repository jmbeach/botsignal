## ADDED Requirements

### Requirement: Dismiss older notification for same session
The system SHALL dismiss any existing pending notification for a `session_id` before sending a new notification for that same `session_id`.

#### Scenario: Second notification replaces first for same session
- **WHEN** a `POST /notify` request is received for `session_id: "abc"` and there is already a pending notification for `session_id: "abc"`
- **THEN** the existing pending notification for `session_id: "abc"` is removed from the pending list and its macOS notification is dismissed, and the new notification is sent and added to the pending list

#### Scenario: Notification for different session is unaffected
- **WHEN** a `POST /notify` request is received for `session_id: "abc"` and there is a pending notification for `session_id: "xyz"`
- **THEN** the pending notification for `session_id: "xyz"` remains in the pending list and its macOS notification stays visible

#### Scenario: First notification for a session with no existing pending
- **WHEN** a `POST /notify` request is received for `session_id: "abc"` and there are no pending notifications for that session
- **THEN** the notification is sent and added to the pending list without dismissing anything

### Requirement: At most one pending notification per session
The pending notification list SHALL contain at most one entry per `session_id` at any time.

#### Scenario: Rapid successive notifications for same session
- **WHEN** three `POST /notify` requests arrive in quick succession for the same `session_id`
- **THEN** only the most recent notification remains in the pending list for that session
