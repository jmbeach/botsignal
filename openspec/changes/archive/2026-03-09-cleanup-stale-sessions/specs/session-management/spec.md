## MODIFIED Requirements

### Requirement: Remove a session via REST API
The system SHALL accept `POST /session-remove` requests to deregister a Claude session. Sessions MAY also be removed automatically by the stale session reaper when the backing process is no longer running.

#### Scenario: Successful session remove
- **WHEN** a `POST /session-remove` request is received with a JSON body containing `session_id`
- **THEN** the daemon removes the session from its internal state and responds with `200 OK`

#### Scenario: Remove non-existent session
- **WHEN** a `POST /session-remove` request is received with a `session_id` that does not exist
- **THEN** the daemon responds with `200 OK` (idempotent)

#### Scenario: Automatic removal of stale session
- **WHEN** the stale session reaper detects a session whose backing process is no longer running (after grace period)
- **THEN** the session is removed from internal state without requiring an API call
