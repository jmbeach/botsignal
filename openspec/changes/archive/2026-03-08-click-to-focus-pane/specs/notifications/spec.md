## MODIFIED Requirements

### Requirement: Receive notification via REST API
The system SHALL accept `POST /notify` requests containing Claude notification hook payloads. The system SHALL send the notification asynchronously and add the handle to the polling thread for click detection.

#### Scenario: Permission prompt notification
- **WHEN** a `POST /notify` request is received with `notification_type: "permission_prompt"`
- **THEN** the daemon sends the notification, adds the handle to the polling thread, and responds with `200 OK`

#### Scenario: Notification with tmux pane
- **WHEN** a `POST /notify` request is received with a valid `tmux_pane`
- **THEN** the daemon passes the `tmux_pane` to the notifier so the click handler can focus that pane

#### Scenario: Notification without tmux pane
- **WHEN** a `POST /notify` request is received without a `tmux_pane`
- **THEN** the daemon sends the notification; the click handler activates the terminal application only

#### Scenario: Notification for unknown session
- **WHEN** a `POST /notify` request is received with a `session_id` that is not currently tracked
- **THEN** the daemon responds with `200 OK` and stores the notification (the session may be added later)

### Requirement: Notification data model
Each notification SHALL contain: `session_id`, `message`, `title`, and `notification_type`. Valid notification types are: `permission_prompt`, `idle_prompt`, `auth_success`, `elicitation_dialog`. The `Notifier` trait SHALL accept an optional `pane_id` and a terminal app name for click handling.

#### Scenario: All notification fields present
- **WHEN** a notification is received with all fields
- **THEN** the daemon stores `session_id`, `message`, `title`, and `notification_type`

#### Scenario: Notifier receives pane context
- **WHEN** the notifier is called with a `pane_id`
- **THEN** it sends the notification asynchronously and adds the handle (with pane context) to the polling thread, which activates the terminal and focuses the pane on click
