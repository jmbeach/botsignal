## ADDED Requirements

### Requirement: Background stale session reaper
The daemon SHALL spawn a background task at startup that periodically checks for and removes stale sessions.

#### Scenario: Reaper starts with daemon
- **WHEN** the daemon starts
- **THEN** a background stale-session-cleanup task is spawned that runs periodically

#### Scenario: Periodic sweep interval
- **WHEN** the reaper task is running
- **THEN** it SHALL perform a sweep every 30 seconds

### Requirement: Stale session detection
The system SHALL detect a session as stale when no running `claude` process has a CWD matching the session's CWD.

#### Scenario: Session process has exited
- **WHEN** a sweep runs and a tracked session's CWD does not match any running claude process's CWD
- **THEN** the session is marked as a stale candidate

#### Scenario: Session process is still running
- **WHEN** a sweep runs and a tracked session's CWD matches a running claude process's CWD
- **THEN** the session is NOT marked as stale

#### Scenario: Tmux session pane no longer exists
- **WHEN** a sweep runs and a tracked tmux session's pane ID is no longer present in `tmux list-panes`
- **THEN** the session is marked as a stale candidate

### Requirement: Grace period before removal
The system SHALL require a session to be detected as stale on two consecutive sweeps before removing it, providing a ~60-second grace period.

#### Scenario: First stale detection
- **WHEN** a session is detected as stale for the first time
- **THEN** the session is NOT removed but is recorded as a stale candidate

#### Scenario: Second consecutive stale detection
- **WHEN** a session that was previously recorded as a stale candidate is detected as stale again on the next sweep
- **THEN** the session SHALL be removed from state

#### Scenario: Session recovers between sweeps
- **WHEN** a session was recorded as a stale candidate but a matching claude process is found on the next sweep
- **THEN** the stale candidate record is cleared and the session is retained

### Requirement: Stale session removal logging
The system SHALL log each automatic session removal at `info` level.

#### Scenario: Stale session removed
- **WHEN** a stale session is removed by the reaper
- **THEN** an info-level log message is emitted containing the session_id and indicating it was removed due to stale process detection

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
