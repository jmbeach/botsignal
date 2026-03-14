## ADDED Requirements

### Requirement: Parse permission mode from transcript file
The system SHALL extract the `permissionMode` value from a Claude Code transcript `.jsonl` file by reading `user`-type entries.

#### Scenario: Transcript contains user entries with permissionMode
- **WHEN** a transcript file contains `user`-type JSONL entries with a `permissionMode` field
- **THEN** the system SHALL return the `permissionMode` value from the last `user`-type entry in the file

#### Scenario: Permission mode changes mid-session
- **WHEN** a transcript file contains multiple `user`-type entries with different `permissionMode` values (e.g., first entry has `"default"`, later entry has `"acceptEdits"`)
- **THEN** the system SHALL return the value from the most recent (last) `user`-type entry

#### Scenario: Transcript contains no user entries
- **WHEN** a transcript file contains only non-`user`-type entries (e.g., `file-history-snapshot`, `system`)
- **THEN** the system SHALL return `None`

#### Scenario: Transcript file does not exist or is unreadable
- **WHEN** the transcript file path does not exist or cannot be read
- **THEN** the system SHALL return `None` without erroring

#### Scenario: Malformed JSONL lines
- **WHEN** a transcript file contains lines that are not valid JSON
- **THEN** the system SHALL skip those lines and continue processing remaining lines

### Requirement: Infer session state from transcript entries
The system SHALL provide a function to infer the session activity state from a transcript JSONL file by reading the last entries.

#### Scenario: Idle session — assistant with end_turn
- **WHEN** the transcript's last meaningful entry is an `assistant` type with `stop_reason: "end_turn"`
- **THEN** the function SHALL return `idle`

#### Scenario: Active session — recent user message
- **WHEN** the transcript's last meaningful entry is a `user` type message
- **THEN** the function SHALL return `active`

#### Scenario: Active session — assistant still streaming
- **WHEN** the transcript's last meaningful entry is an `assistant` type without `stop_reason: "end_turn"`
- **THEN** the function SHALL return `active`

#### Scenario: Waiting for permission — pending tool use
- **WHEN** the transcript's last meaningful entry contains a tool use block without a corresponding tool result
- **AND** the tool is not `AskUserQuestion`
- **THEN** the function SHALL return `waiting_for_permission`

#### Scenario: Waiting for user — AskUserQuestion
- **WHEN** the transcript's last meaningful entry contains an `AskUserQuestion` tool use
- **THEN** the function SHALL return `waiting_for_user`

#### Scenario: Empty or unreadable file
- **WHEN** the transcript file is empty, does not exist, or cannot be read
- **THEN** the function SHALL return `active` as a safe default

#### Scenario: Only malformed lines
- **WHEN** all lines in the transcript are malformed JSON
- **THEN** the function SHALL return `active` as a safe default

### Requirement: Read transcript file efficiently from end
The system SHALL read transcript files from the end to avoid loading entire files into memory, as transcripts can grow large during long sessions.

#### Scenario: Large transcript file
- **WHEN** inferring state from a transcript file that is several megabytes in size
- **THEN** the system SHALL only read the last portion of the file (sufficient to find the last few JSONL entries)
- **AND** the system SHALL NOT load the entire file into memory
