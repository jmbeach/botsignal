## ADDED Requirements

### Requirement: Resolve git branch for a session
The system SHALL resolve the current git branch for a session's working directory by running `git rev-parse --abbrev-ref HEAD` in the session's `cwd`. If the session has no `cwd`, git is not installed, or the directory is not a git repository, the branch SHALL be `None`.

#### Scenario: Session with valid git working directory
- **WHEN** a session is created or discovered with a `cwd` that is inside a git repository
- **THEN** the session's `branch` field SHALL contain the current branch name (e.g., `"main"`, `"feature/foo"`)

#### Scenario: Session with non-git working directory
- **WHEN** a session is created or discovered with a `cwd` that is not inside a git repository
- **THEN** the session's `branch` field SHALL be `None`

#### Scenario: Session with no cwd
- **WHEN** a session is created or discovered without a `cwd`
- **THEN** the session's `branch` field SHALL be `None`

#### Scenario: Detached HEAD state
- **WHEN** a session's `cwd` is in a git repository with detached HEAD
- **THEN** the session's `branch` field SHALL contain `"HEAD"` (the output of `git rev-parse --abbrev-ref HEAD` in detached state)

### Requirement: Resolve tmux context for a session
The system SHALL resolve the tmux session name and window name for any session that has a `tmux_pane` value. Resolution SHALL use the existing `resolve_tmux_context` function. If resolution fails (tmux unavailable, invalid pane), the fields SHALL be `None`.

#### Scenario: Session with valid tmux pane
- **WHEN** a session is created or discovered with a valid `tmux_pane` and tmux is available
- **THEN** the session's `tmux_session_name` SHALL contain the tmux session name and `tmux_window_name` SHALL contain the tmux window name

#### Scenario: Session with no tmux pane
- **WHEN** a session is created or discovered without a `tmux_pane`
- **THEN** the session's `tmux_session_name` and `tmux_window_name` SHALL both be `None`

#### Scenario: Tmux unavailable
- **WHEN** a session has a `tmux_pane` but tmux is not installed or the pane ID is invalid
- **THEN** the session's `tmux_session_name` and `tmux_window_name` SHALL both be `None`

### Requirement: Enrichment applies to all session entry paths
The system SHALL enrich sessions with branch, tmux session name, and tmux window name regardless of how the session enters the system — whether via `POST /session-add`, startup process discovery, or tmux pane scanning.

#### Scenario: Session added via hook
- **WHEN** a session is added via `POST /session-add` with `cwd` and `tmux_pane`
- **THEN** the stored session SHALL have `branch`, `tmux_session_name`, and `tmux_window_name` populated

#### Scenario: Session discovered at startup
- **WHEN** a session is discovered via process discovery at daemon startup
- **THEN** the stored session SHALL have `branch`, `tmux_session_name`, and `tmux_window_name` populated (where applicable)

#### Scenario: Session discovered via tmux pane scan
- **WHEN** a session is discovered via tmux pane scanning at daemon startup
- **THEN** the stored session SHALL have `branch`, `tmux_session_name`, and `tmux_window_name` populated
