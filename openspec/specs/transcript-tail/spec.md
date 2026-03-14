## ADDED Requirements

### Requirement: Read last N JSON lines from transcript
The system SHALL provide a function that reads a transcript `.jsonl` file and returns the last 5 valid JSON-parsed lines as `serde_json::Value` objects.

#### Scenario: Transcript file with more than 5 lines
- **WHEN** a transcript file exists with 10 valid JSON lines
- **THEN** the function SHALL return the last 5 lines as parsed JSON values in order

#### Scenario: Transcript file with fewer than 5 lines
- **WHEN** a transcript file exists with 3 valid JSON lines
- **THEN** the function SHALL return all 3 lines as parsed JSON values

#### Scenario: Transcript file does not exist
- **WHEN** the transcript path points to a non-existent file
- **THEN** the function SHALL return `None`

#### Scenario: Transcript file with invalid JSON lines
- **WHEN** a transcript file contains some lines that are not valid JSON
- **THEN** the function SHALL skip invalid lines and return up to 5 valid JSON lines from the end

#### Scenario: Empty transcript file
- **WHEN** the transcript file exists but is empty
- **THEN** the function SHALL return an empty vector
