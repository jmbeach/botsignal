## MODIFIED Requirements

### Requirement: Session data model
Each session object SHALL contain the following fields from the hook payload: `session_id`, `transcript_path`, `cwd`, `permission_mode`, `tmux_pane`, `terminal_app`, `current_state`, and `last_updated`. The `last_updated` field SHALL be a UTC timestamp indicating when the session's state was last changed. For sessions discovered via process discovery, `permission_mode` SHALL be populated by parsing the transcript file contents, and `last_updated` SHALL be set to the transcript file's filesystem modification time.

#### Scenario: Full session payload
- **WHEN** a session is added with all hook fields present
- **THEN** the stored session contains `session_id`, `transcript_path`, `cwd`, `permission_mode`, `tmux_pane`, `terminal_app`, `current_state`, and `last_updated`

#### Scenario: Session added via hook has active state and current timestamp
- **WHEN** a session is added via `POST /session-add`
- **THEN** the session's `current_state` SHALL be `active`
- **AND** the session's `last_updated` SHALL be set to the current UTC time

#### Scenario: Session discovered via process discovery
- **WHEN** a session is discovered at startup via process discovery with a valid transcript file
- **THEN** the stored session's `permission_mode` SHALL be populated from the transcript file's most recent `permissionMode` value
- **AND** the stored session's `last_updated` SHALL be set to the transcript file's filesystem modification time

#### Scenario: Discovered session with unreadable transcript
- **WHEN** a session is discovered at startup and the transcript file's modification time cannot be read
- **THEN** the stored session's `last_updated` SHALL be `None`

### Requirement: last_updated updates on hook events
The system SHALL update a session's `last_updated` timestamp to the current UTC time whenever a hook event modifies the session's state.

#### Scenario: Notify hook updates last_updated
- **WHEN** a `POST /notify` request is received for an existing session
- **THEN** the session's `last_updated` SHALL be updated to the current UTC time

#### Scenario: State update updates last_updated
- **WHEN** a `POST /state-update` request is received for an existing session
- **THEN** the session's `last_updated` SHALL be updated to the current UTC time

#### Scenario: last_updated exposed in status endpoint
- **WHEN** a `GET /status` request is received
- **THEN** each session object in the response SHALL include a `last_updated` field (which MAY be `null`)
