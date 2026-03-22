### Requirement: Receive notification via REST API
The system SHALL accept `POST /notify` requests containing Claude notification hook payloads. Before sending the notification, the system SHALL dismiss any existing pending notification for the same `session_id`. The system SHALL then check whether the notification's source pane is currently focused (tmux: session attached + window active + pane active + terminal frontmost; non-tmux: terminal frontmost + single window); if so, it SHALL skip the desktop notification but still update session state and respond with `200 OK`.

#### Scenario: Permission prompt notification when pane is not focused
- **WHEN** a `POST /notify` request is received with `notification_type: "permission_prompt"`
- **AND** the source pane is NOT focused
- **THEN** the daemon dismisses any existing pending notification for the same `session_id`, sends the new notification, stores it associated with the `session_id`, and responds with `200 OK`

#### Scenario: Permission prompt notification when pane is focused
- **WHEN** a `POST /notify` request is received with `notification_type: "permission_prompt"`
- **AND** the source pane IS focused and terminal is frontmost
- **THEN** the daemon dismisses any existing pending notification for the same `session_id`, skips sending the desktop notification, updates session state to `waiting_for_permission`, does NOT add a new pending entry, and responds with `200 OK`

#### Scenario: Stop notification when pane is focused
- **WHEN** a `POST /notify` request is received with `notification_type: "stop"`
- **AND** the source pane IS focused and terminal is frontmost
- **THEN** the daemon dismisses any existing pending notification for the same `session_id`, skips sending the desktop notification, updates session state to `idle`, and responds with `200 OK`

#### Scenario: Notification for unknown session
- **WHEN** a `POST /notify` request is received with a `session_id` that is not currently tracked
- **THEN** the daemon responds with `404 Not Found`

### Requirement: Notification data model
Each notification SHALL contain: `session_id`, `message`, `title`, and `notification_type`. Valid notification types are: `permission_prompt`, `idle_prompt`, `auth_success`, `elicitation_dialog`.

#### Scenario: All notification fields present
- **WHEN** a notification is received with all fields
- **THEN** the daemon stores `session_id`, `message`, `title`, and `notification_type`
