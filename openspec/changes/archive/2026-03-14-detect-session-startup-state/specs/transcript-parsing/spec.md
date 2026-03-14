## ADDED Requirements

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
