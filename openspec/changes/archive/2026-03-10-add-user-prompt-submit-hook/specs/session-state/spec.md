## ADDED Requirements

### Requirement: State transitions from UserPromptSubmit hook
The system SHALL transition a session's state to `active` when a UserPromptSubmit event is received for that session, completing the idle→active cycle.

#### Scenario: UserPromptSubmit sets session to active
- **WHEN** a `POST /state-update` request is received with `session_id` and `state: "active"` triggered by the UserPromptSubmit hook
- **THEN** the session's `current_state` SHALL be updated to `active`

#### Scenario: UserPromptSubmit for already-active session is idempotent
- **WHEN** a `POST /state-update` request sets `state: "active"` for a session that is already `active`
- **THEN** the session's `current_state` SHALL remain `active` and the system SHALL respond with `200 OK`
