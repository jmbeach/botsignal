## MODIFIED Requirements

### Requirement: Endpoint returns transcript messages since previous state change [MSGS-001]
The system SHALL expose `GET /sessions/:session_id/messages-since-state-change` which returns every transcript JSONL entry that appears in the session's transcript after the message uuid recorded in `prev_state_change_message_uuid` (i.e. the anchor captured at the *previous* state transition), up to and including the current end of the transcript at fetch time. The window is open-ended on the right: there is no upper cutoff at `last_state_change_message_uuid`, so any entries that have been appended since the most recent transition are also included.

The response SHALL be a JSON object containing:
- `session_id` (string) — the requested session id
- `anchor_uuid` (string or null) — the value of `prev_state_change_message_uuid` used to resolve the window
- `anchor_found` (boolean) — `true` if `anchor_uuid` was found in the transcript and used to delimit the window; `false` otherwise (anchor null, anchor missing from transcript, transcript unreadable)
- `messages` (array of raw transcript JSONL entries) — every entry from the line *after* the anchor through end-of-file, in file order; includes uuid-less entries and `isSidechain: true` entries

#### Scenario: Returns messages from previous-transition anchor through end-of-file
- **WHEN** a `GET /sessions/:session_id/messages-since-state-change` request is received for a known session whose `prev_state_change_message_uuid` matches a line in the transcript
- **THEN** the system SHALL respond `200 OK` with `anchor_found: true` and `messages` containing every JSONL entry that follows the matching line through the end of the transcript, in file order

#### Scenario: Anchor not found in transcript
- **WHEN** a request is received for a known session whose `prev_state_change_message_uuid` is set but no transcript line has that uuid (e.g. transcript rotated)
- **THEN** the system SHALL respond `200 OK` with `anchor_found: false` and `messages: []`

#### Scenario: No previous transition recorded yet
- **WHEN** a request is received for a known session whose `prev_state_change_message_uuid` is `null` (fewer than two real `current_state` transitions have been observed)
- **THEN** the system SHALL respond `200 OK` with `anchor_uuid: null`, `anchor_found: false`, and `messages` containing every JSONL entry in the transcript

#### Scenario: Unknown session
- **WHEN** a request is received for a `session_id` that does not exist
- **THEN** the system SHALL respond `404 Not Found`

#### Scenario: Transcript unreadable
- **WHEN** a request is received for a known session whose transcript file is missing or unreadable
- **THEN** the system SHALL respond `200 OK` with `anchor_found: false` and `messages: []`
