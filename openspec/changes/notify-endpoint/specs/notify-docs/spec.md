## ADDED Requirements

### Requirement: /notify endpoint is documented in Endpoints.md
The `docs/Endpoints.md` file SHALL include full documentation for the `POST /notify` endpoint, following the same format as existing endpoints.

#### Scenario: Endpoint documentation includes request schema
- **WHEN** a developer reads `docs/Endpoints.md`
- **THEN** there SHALL be a `POST /notify` section with a request body table listing `session_id` (required), `message` (required), `title` (required), `notification_type` (required), and `tmux_pane` (optional)

#### Scenario: Endpoint documentation includes response codes
- **WHEN** a developer reads the `POST /notify` section
- **THEN** it SHALL document the `200 OK` response for successful notifications and `422` for missing required fields

#### Scenario: Endpoint documentation includes example request
- **WHEN** a developer reads the `POST /notify` section
- **THEN** it SHALL include a `curl` example showing a complete notify request

### Requirement: notify CLI command is documented in README.md
The `README.md` SHALL document the `claudewatch notify` command and include it in the API reference table.

#### Scenario: README includes notify in quick start
- **WHEN** a user reads the README quick start section
- **THEN** there SHALL be an example showing `claudewatch notify` usage with stdin JSON

#### Scenario: README API reference table includes /notify
- **WHEN** a user reads the API Reference table in README
- **THEN** there SHALL be a row for `POST /notify` with description "Send a macOS notification" or similar

### Requirement: Notification hook setup is documented in HookSetup.md
The `docs/HookSetup.md` file SHALL include configuration for the `Notification` hook event, following the same format as existing hook documentation.

#### Scenario: Hook setup includes Notification hook config
- **WHEN** a developer reads `docs/HookSetup.md`
- **THEN** there SHALL be a `Notification` entry in the hooks config JSON example showing `claudewatch notify $TMUX_PANE`

#### Scenario: Hook setup documents Notification stdin payload
- **WHEN** a developer reads `docs/HookSetup.md`
- **THEN** there SHALL be an example of the Notification hook stdin JSON payload with fields `session_id`, `message`, `title`, `notification_type`, `hook_event_name`, `transcript_path`, `cwd`, `permission_mode`

#### Scenario: Hook setup documents notification types
- **WHEN** a developer reads `docs/HookSetup.md`
- **THEN** there SHALL be a list of valid `notification_type` values: `permission_prompt`, `idle_prompt`, `auth_success`, `elicitation_dialog`
