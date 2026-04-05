## MODIFIED Requirements

### Requirement: Notification data model
Each notification SHALL contain: `session_id`, `message`, `title`, and `notification_type`. Valid notification types are: `permission_prompt`, `idle_prompt`, `auth_success`, `elicitation_dialog`. The notification data model SHALL be platform-independent; platform-specific behavior is encapsulated in the `Platform` implementation. The notification dispatch flow SHALL resolve the appropriate sound value from settings before calling `platform.send_notification()`.

#### Scenario: All notification fields present
- **WHEN** a notification is received with all fields
- **THEN** the daemon stores `session_id`, `message`, `title`, and `notification_type`, resolves the sound configuration for the notification type, and dispatches via `platform.send_notification()` with the resolved sound

#### Scenario: Notification dispatched with resolved sound
- **WHEN** a notification with `notification_type = "stop"` is dispatched
- **AND** `sound_overrides` has `stop = "Hero"`
- **THEN** `platform.send_notification()` SHALL be called with `sound = Some("Hero")`
