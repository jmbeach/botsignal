## ADDED Requirements

### Requirement: Reaper sweep diagnostic logging
The system SHALL emit `debug`-level log messages during each reaper sweep to expose the data used for stale-session decisions.

#### Scenario: Process enumeration result logged
- **WHEN** a reaper sweep begins and `enumerate_claude_processes()` is called
- **THEN** a debug log SHALL be emitted containing the count of discovered processes and each process's CWD

#### Scenario: Empty process list flagged
- **WHEN** `enumerate_claude_processes()` returns an empty list
- **THEN** a debug log SHALL be emitted explicitly indicating that no claude processes were found

#### Scenario: Session liveness check logged
- **WHEN** a session's CWD is compared against the set of process CWDs
- **THEN** a debug log SHALL be emitted for each session containing the session_id, the session's CWD, and whether it was found alive or flagged as stale

#### Scenario: Sweep summary logged
- **WHEN** a reaper sweep completes
- **THEN** a debug log SHALL be emitted containing the count of sessions checked, sessions newly added to stale_candidates, and sessions removed
