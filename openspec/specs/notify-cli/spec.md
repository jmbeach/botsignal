## Requirements

### Requirement: CLI notify command reads hook JSON from stdin and forwards to daemon
The `claudewatch notify` command SHALL read the Notification hook JSON payload from stdin, optionally accept a tmux pane ID argument, and forward the combined payload to the daemon's `/notify` endpoint. For `PreToolUse` events where `tool_name` is `AskUserQuestion`, the CLI SHALL use a truncated preview of the question text as the notification title, prefixed with `"Q: "` and truncated to 80 characters.

#### Scenario: Successful notify with tmux pane
- **WHEN** the user runs `claudewatch notify %42` and provides valid Notification hook JSON on stdin
- **THEN** the CLI SHALL POST to `http://127.0.0.1:{port}/notify` with the hook fields plus `tmux_pane` set to "%42"
- **THEN** the CLI SHALL exit with code 0

#### Scenario: Successful notify without tmux pane
- **WHEN** the user runs `claudewatch notify` (no pane argument) and provides valid Notification hook JSON on stdin
- **THEN** the CLI SHALL POST to `/notify` without a `tmux_pane` field
- **THEN** the CLI SHALL exit with code 0

#### Scenario: AskUserQuestion notification title uses question preview
- **WHEN** the CLI receives a `PreToolUse` hook payload with `tool_name: "AskUserQuestion"` and `tool_input.question` containing "What database should we use for the new analytics service?"
- **THEN** the notification title SHALL be `"Q: What database should we use for the new analytics service?"` (truncated to 80 characters if longer)
- **THEN** the notification message body SHALL contain the question text truncated to 200 characters

#### Scenario: AskUserQuestion with missing question text
- **WHEN** the CLI receives a `PreToolUse` hook payload with `tool_name: "AskUserQuestion"` but `tool_input.question` is absent
- **THEN** the notification title SHALL fall back to `"Claude has a question"`

#### Scenario: AskUserQuestion with long question text
- **WHEN** the CLI receives a `PreToolUse` hook payload with `tool_name: "AskUserQuestion"` and `tool_input.question` is longer than 80 characters
- **THEN** the notification title SHALL be truncated to 80 characters with `"..."` appended
- **THEN** the notification message body SHALL contain the full question truncated to 200 characters

### Requirement: CLI handles daemon not running
The CLI SHALL handle the case where the daemon is not reachable.

#### Scenario: Daemon not running
- **WHEN** the CLI attempts to POST to `/notify` and the daemon is not running
- **THEN** the CLI SHALL print an error to stderr and exit with a non-zero exit code

### Requirement: CLI respects CLAUDEWATCH_PORT
The CLI `notify` command SHALL use the `CLAUDEWATCH_PORT` environment variable when set.

#### Scenario: Custom port
- **WHEN** `CLAUDEWATCH_PORT` is set to `9999`
- **THEN** the CLI SHALL POST to `http://127.0.0.1:9999/notify`
