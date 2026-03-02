## ADDED Requirements

### Requirement: Daemon accepts notification via POST /notify
The daemon SHALL accept a `POST /notify` request with a JSON body containing notification details, resolve tmux context from the request's optional `tmux_pane` field, and send a macOS Notification Center alert.

#### Scenario: Successful notification with tmux pane
- **WHEN** a POST request is sent to `/notify` with body `{"session_id": "abc123", "message": "Claude needs your permission to use Bash", "title": "Permission needed", "notification_type": "permission_prompt", "tmux_pane": "%42"}`
- **WHEN** tmux reports session name "myproject" and window name "main" for pane "%42"
- **THEN** the daemon SHALL send a macOS notification with title "Permission needed", subtitle "myproject [main]", and body "Claude needs your permission to use Bash"
- **THEN** the endpoint SHALL return HTTP 200

#### Scenario: Notification without tmux pane
- **WHEN** a POST request is sent to `/notify` with body `{"session_id": "abc123", "message": "Claude is idle", "title": "Idle", "notification_type": "idle_prompt"}`
- **THEN** the daemon SHALL send a macOS notification with title "Idle" and body "Claude is idle" with no subtitle
- **THEN** the endpoint SHALL return HTTP 200

#### Scenario: Notification with tmux session name only (no window name)
- **WHEN** a POST request is sent to `/notify` with a `tmux_pane`
- **WHEN** tmux returns a session name but window name resolution fails
- **THEN** the subtitle SHALL be the session name only (no brackets)

### Requirement: Daemon resolves tmux context on-demand from request pane ID
When processing a `/notify` request that includes a `tmux_pane` field, the daemon SHALL resolve the tmux session name and window name on-demand.

#### Scenario: Tmux context resolved from request pane ID
- **WHEN** a `/notify` request arrives with `tmux_pane` set to "%42"
- **THEN** the daemon SHALL resolve both the session name and window name in a single tmux call

#### Scenario: Tmux not available
- **WHEN** a `/notify` request arrives with a `tmux_pane` but tmux is not installed
- **THEN** the daemon SHALL proceed without tmux context (no subtitle)

### Requirement: Notify request validates required fields
The `/notify` endpoint SHALL require `session_id`, `message`, and `title` fields.

#### Scenario: Missing required field
- **WHEN** a POST request is sent to `/notify` without `session_id`
- **THEN** the endpoint SHALL return HTTP 422

### Requirement: Notify endpoint accepts all notification types
The `/notify` endpoint SHALL accept `notification_type` values of `permission_prompt`, `idle_prompt`, `auth_success`, and `elicitation_dialog`.

#### Scenario: Each notification type is accepted
- **WHEN** a POST request is sent to `/notify` with `notification_type` set to any of `permission_prompt`, `idle_prompt`, `auth_success`, `elicitation_dialog`
- **THEN** the endpoint SHALL return HTTP 200

#### Scenario: Unknown notification type is accepted
- **WHEN** a POST request is sent to `/notify` with an unrecognized `notification_type` value
- **THEN** the endpoint SHALL still return HTTP 200 and send the notification (forward-compatible)
