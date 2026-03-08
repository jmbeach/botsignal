## MODIFIED Requirements

### Requirement: Session data model
Each session object SHALL contain the following fields from the hook payload: `session_id`, `transcript_path`, `cwd`, `permission_mode`, and the optional `tmux_pane` from the CLI argument. Sessions discovered via process scanning SHALL use the same data model, with `tmux_pane` and `permission_mode` set to `None` when not available.

#### Scenario: Full session payload
- **WHEN** a session is added with all hook fields present
- **THEN** the stored session contains `session_id`, `transcript_path`, `cwd`, `permission_mode`, and `tmux_pane`

#### Scenario: Process-discovered session payload
- **WHEN** a session is added via process discovery
- **THEN** the stored session contains `session_id`, `transcript_path`, and `cwd` from the discovered data, with `tmux_pane` and `permission_mode` set to `None`
