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
