## ADDED Requirements

### Requirement: Session pinning model
The `Session` struct SHALL include a `pinned` boolean field that defaults to `false`. The field SHALL be serialized in all API responses and WebSocket broadcasts that include session data.

#### Scenario: New session defaults to unpinned
- **WHEN** a session is registered via `POST /session-add`
- **THEN** the session's `pinned` field SHALL be `false`

#### Scenario: Pinned field included in status response
- **WHEN** a `GET /status` request is received
- **THEN** each session object in the `claudes` array SHALL include a `pinned` boolean field

### Requirement: Pin endpoint
The system SHALL accept `POST /pin` requests to set a session's pinned state.

#### Scenario: Pin a session
- **WHEN** a `POST /pin` request is received with `session_id` and `pinned: true`
- **THEN** the session's `pinned` field SHALL be set to `true`
- **AND** the system SHALL respond with `200 OK`
- **AND** a `StateChanged` broadcast event SHALL be emitted

#### Scenario: Unpin a session
- **WHEN** a `POST /pin` request is received with `session_id` and `pinned: false`
- **THEN** the session's `pinned` field SHALL be set to `false`
- **AND** the system SHALL respond with `200 OK`
- **AND** a `StateChanged` broadcast event SHALL be emitted

#### Scenario: Pin request for unknown session
- **WHEN** a `POST /pin` request is received for a session that does not exist
- **THEN** the system SHALL respond with `404 Not Found`

#### Scenario: Pin request is idempotent
- **WHEN** a `POST /pin` request sets `pinned: true` for a session that is already pinned
- **THEN** the session's `pinned` field SHALL remain `true` and the system SHALL respond with `200 OK`
