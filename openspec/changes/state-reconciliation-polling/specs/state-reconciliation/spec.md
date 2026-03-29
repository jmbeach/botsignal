## ADDED Requirements

### Requirement: Periodic state reconciliation
The system SHALL compare cached session fields against actual system state during each poll cycle. When a discrepancy is detected, the system SHALL update the cached value to match reality and broadcast a `SessionUpdated` event.

#### Scenario: CWD drift detected and corrected
- **WHEN** a poll cycle runs and a cached session's `cwd` does not match the actual `cwd` of its corresponding running Claude process
- **THEN** the session's `cwd` SHALL be updated to the actual value
- **AND** a `SessionUpdated` broadcast event SHALL be emitted with the corrected session snapshot

#### Scenario: Branch re-derived after CWD correction
- **WHEN** a session's `cwd` is corrected by reconciliation
- **THEN** the session's `branch` SHALL be re-derived from the new `cwd` using git
- **AND** a `SessionUpdated` broadcast event SHALL be emitted

#### Scenario: No discrepancy found
- **WHEN** a poll cycle runs and all cached session fields match actual system state
- **THEN** no reconciliation updates SHALL be produced
- **AND** no additional broadcast events SHALL be emitted

#### Scenario: Process enumeration failure is non-fatal
- **WHEN** process enumeration fails or returns an empty list during a poll cycle
- **THEN** the reconciliation phase SHALL be skipped for that cycle
- **AND** existing cached state SHALL remain unchanged

### Requirement: Reconciliation uses process enumeration
The system SHALL enumerate running Claude processes once per poll cycle (outside the state lock) and use the results to reconcile cached session fields.

#### Scenario: Process list collected without holding lock
- **WHEN** the poll cycle begins
- **THEN** `enumerate_claude_processes()` SHALL be called before acquiring the state lock
- **AND** the result SHALL be used for both reconciliation checks and applied while holding the lock

#### Scenario: Session with no matching process is not modified by reconciliation
- **WHEN** a cached session has no corresponding running process in the enumerated list
- **THEN** reconciliation SHALL NOT modify that session's fields
- **AND** the reaper (separate system) remains responsible for removing dead sessions

### Requirement: Reconciliation preserves three-phase architecture
The reconciliation logic SHALL follow the existing collect-check-apply pattern to minimize lock hold time. Field comparison and process enumeration SHALL occur without holding the state lock.

#### Scenario: Lock held only during collect and apply phases
- **WHEN** reconciliation runs during a poll cycle
- **THEN** the state lock SHALL be acquired only to collect current cached values and to apply corrections
- **AND** all comparison logic and process enumeration SHALL execute without the lock
