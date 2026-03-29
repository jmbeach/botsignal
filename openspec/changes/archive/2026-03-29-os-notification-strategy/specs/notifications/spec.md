## MODIFIED Requirements

### Requirement: Receive notification via REST API
The system SHALL accept `POST /notify` requests containing Claude notification hook payloads. The notify handler SHALL call `Platform::send_notification()`, which handles dedup internally. The handler SHALL NOT directly manage pending notification lists or call dedup functions.

#### Scenario: Permission prompt notification
- **WHEN** a `POST /notify` request is received with `notification_type: "permission_prompt"`
- **THEN** the daemon calls `platform.send_notification()` (which internally handles dedup), and responds with `200 OK`

#### Scenario: Notification for unknown session
- **WHEN** a `POST /notify` request is received with a `session_id` that is not currently tracked
- **THEN** the daemon responds with `200 OK` and sends the notification via `platform.send_notification()`

### Requirement: Notification data model
Each notification SHALL contain: `session_id`, `message`, `title`, and `notification_type`. Valid notification types are: `permission_prompt`, `idle_prompt`, `auth_success`, `elicitation_dialog`. The notification data model SHALL be platform-independent; platform-specific behavior is encapsulated in the `Platform` implementation.

#### Scenario: All notification fields present
- **WHEN** a notification is received with all fields
- **THEN** the daemon stores `session_id`, `message`, `title`, and `notification_type` and dispatches via `platform.send_notification()`
