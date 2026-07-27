# messages-since-state-change Specification

## Purpose
TBD - created by archiving change messages-since-state-change-endpoint. Update Purpose after archive.
## Requirements
### Requirement: Endpoint returns transcript messages since last state change [MSGS-001]
The system SHALL expose `GET /sessions/:session_id/messages-since-state-change` which returns every transcript JSONL entry that appears in the session's transcript after the message uuid recorded at the time of the session's most recent state transition. The response SHALL be a JSON object containing `session_id`, `anchor_uuid` (string or null), `anchor_found` (boolean), and `messages` (array of raw transcript JSONL entries).

#### Scenario: Returns messages after the anchor
- **WHEN** a `GET /sessions/:session_id/messages-since-state-change` request is received for a known session whose `last_state_change_message_uuid` matches a line in the transcript
- **THEN** the system SHALL respond `200 OK` with `anchor_found: true` and `messages` containing every JSONL entry that follows the matching line, in file order

#### Scenario: Anchor not found in transcript
- **WHEN** a request is received for a known session whose `last_state_change_message_uuid` is set but no transcript line has that uuid (e.g. transcript rotated)
- **THEN** the system SHALL respond `200 OK` with `anchor_found: false` and `messages: []`

#### Scenario: No anchor recorded yet
- **WHEN** a request is received for a known session whose `last_state_change_message_uuid` is `null` (no state change has been observed since the session was registered)
- **THEN** the system SHALL respond `200 OK` with `anchor_uuid: null`, `anchor_found: false`, and `messages` containing every JSONL entry in the transcript

#### Scenario: Unknown session
- **WHEN** a request is received for a `session_id` that does not exist
- **THEN** the system SHALL respond `404 Not Found`

#### Scenario: Transcript unreadable
- **WHEN** a request is received for a known session whose transcript file is missing or unreadable
- **THEN** the system SHALL respond `200 OK` with `anchor_found: false` and `messages: []`

