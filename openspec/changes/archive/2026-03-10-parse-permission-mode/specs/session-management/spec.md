## MODIFIED Requirements

### Requirement: Session data model
Each session object SHALL contain the following fields from the hook payload: `session_id`, `transcript_path`, `cwd`, `permission_mode`, and the optional `tmux_pane` from the CLI argument. For sessions discovered via process discovery, `permission_mode` SHALL be populated by parsing the transcript file contents.

#### Scenario: Full session payload
- **WHEN** a session is added with all hook fields present
- **THEN** the stored session contains `session_id`, `transcript_path`, `cwd`, `permission_mode`, and `tmux_pane`

#### Scenario: Session discovered via process discovery
- **WHEN** a session is discovered at startup via process discovery with a valid transcript file
- **THEN** the stored session's `permission_mode` SHALL be populated from the transcript file's most recent `permissionMode` value

#### Scenario: Discovered session with no permission mode in transcript
- **WHEN** a session is discovered at startup via process discovery and the transcript file contains no `permissionMode` value
- **THEN** the stored session's `permission_mode` SHALL be `None`
