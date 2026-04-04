## MODIFIED Requirements

### Requirement: Stale session detection
The system SHALL detect a session as stale when no running `claude` process has a CWD matching the session's CWD. Processes with unknown CWDs (`None`) are included in the process list but do not match any session's CWD.

#### Scenario: Session process has exited
- **WHEN** a sweep runs and a tracked session's CWD does not match any running claude process's CWD
- **THEN** the session is marked as a stale candidate

#### Scenario: Session process is still running
- **WHEN** a sweep runs and a tracked session's CWD matches a running claude process's CWD
- **THEN** the session is NOT marked as stale

#### Scenario: Tmux session pane no longer exists
- **WHEN** a sweep runs and a tracked tmux session's pane ID is no longer present in `tmux list-panes`
- **THEN** the session is marked as a stale candidate
