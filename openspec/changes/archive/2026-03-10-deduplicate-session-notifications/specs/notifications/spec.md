## MODIFIED Requirements

### Requirement: Receive notification via REST API
The system SHALL accept `POST /notify` requests containing Claude notification hook payloads. Before sending the notification, the system SHALL dismiss any existing pending notification for the same `session_id`.

#### Scenario: Permission prompt notification
- **WHEN** a `POST /notify` request is received with `notification_type: "permission_prompt"`
- **THEN** the daemon dismisses any existing pending notification for the same `session_id`, sends the new notification, stores it associated with the `session_id`, and responds with `200 OK`

#### Scenario: Notification for unknown session
- **WHEN** a `POST /notify` request is received with a `session_id` that is not currently tracked
- **THEN** the daemon responds with `200 OK` and stores the notification (the session may be added later), dismissing any prior pending notification for that `session_id`
