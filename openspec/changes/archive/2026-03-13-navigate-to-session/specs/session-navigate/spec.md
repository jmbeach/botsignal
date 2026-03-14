## ADDED Requirements

### Requirement: Navigate to session via API
The system SHALL expose a `POST /navigate` endpoint that accepts a JSON body with a `session_id` field. When called, the system SHALL activate the terminal application and focus the tmux pane associated with the target session.

#### Scenario: Successful navigation to a tmux session
- **WHEN** a client sends `POST /navigate` with `{"session_id": "abc123"}` and session "abc123" exists with a tmux pane
- **THEN** the system SHALL activate the session's terminal application, focus the session's tmux pane, and return HTTP 200

#### Scenario: Session not found
- **WHEN** a client sends `POST /navigate` with a `session_id` that does not exist in the active sessions
- **THEN** the system SHALL return HTTP 404

#### Scenario: Session has no tmux pane
- **WHEN** a client sends `POST /navigate` with a `session_id` for a session that has no `tmux_pane` value
- **THEN** the system SHALL return HTTP 422 with an error message indicating the session cannot be navigated to

#### Scenario: Authentication required
- **WHEN** a client sends `POST /navigate` without a valid Bearer token
- **THEN** the system SHALL return HTTP 401

### Requirement: Navigate to session via CLI
The system SHALL provide a `navigate` CLI subcommand that accepts a `--session-id` argument and sends an authenticated `POST /navigate` request to the running daemon.

#### Scenario: CLI navigates to session
- **WHEN** a user runs `claudewatch navigate --session-id abc123`
- **THEN** the CLI SHALL send `POST /navigate` with `{"session_id": "abc123"}` to the daemon and print a success message

#### Scenario: CLI reports navigation failure
- **WHEN** a user runs `claudewatch navigate --session-id unknown` and the daemon returns 404
- **THEN** the CLI SHALL print an error message indicating the session was not found and exit with a non-zero status code
