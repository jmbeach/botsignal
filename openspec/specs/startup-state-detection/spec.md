## ADDED Requirements

### Requirement: Infer session state from transcript at startup
The system SHALL infer the activity state of discovered sessions by parsing the last entries of their transcript JSONL file during daemon startup, rather than defaulting to unknown/null state.

#### Scenario: Last entry is completed assistant message
- **WHEN** a session is discovered at startup
- **AND** the last JSONL entry is an `assistant` type message with `stop_reason: "end_turn"`
- **THEN** the session's `current_state` SHALL be set to `idle`

#### Scenario: Last entry is a user message
- **WHEN** a session is discovered at startup
- **AND** the last JSONL entry is a `user` type message
- **THEN** the session's `current_state` SHALL be set to `active`

#### Scenario: Last entry is an assistant message without end_turn
- **WHEN** a session is discovered at startup
- **AND** the last JSONL entry is an `assistant` type message without `stop_reason: "end_turn"`
- **THEN** the session's `current_state` SHALL be set to `active`

#### Scenario: Last entry indicates tool permission request
- **WHEN** a session is discovered at startup
- **AND** the last JSONL entry contains a tool use that represents a permission request (e.g., tool use without a corresponding result)
- **THEN** the session's `current_state` SHALL be set to `waiting_for_permission`

#### Scenario: Last entry is AskUserQuestion tool use
- **WHEN** a session is discovered at startup
- **AND** the last JSONL entry contains an `AskUserQuestion` tool use
- **THEN** the session's `current_state` SHALL be set to `waiting_for_user`

#### Scenario: Transcript file is empty or unreadable
- **WHEN** a session is discovered at startup
- **AND** the transcript file is empty or cannot be read
- **THEN** the session's `current_state` SHALL fall back to `active`

#### Scenario: Transcript has no parseable entries
- **WHEN** a session is discovered at startup
- **AND** the transcript file contains only malformed JSON lines
- **THEN** the session's `current_state` SHALL fall back to `active`
