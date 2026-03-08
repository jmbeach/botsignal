## ADDED Requirements

### Requirement: Discover running Claude processes
The system SHALL enumerate all running processes and identify those whose command name is "claude", extracting each process's PID, working directory (CWD), and start time.

#### Scenario: Claude processes are running
- **WHEN** the discovery scan runs and there are processes named "claude"
- **THEN** the system collects each process's PID, CWD, and start time

#### Scenario: No Claude processes are running
- **WHEN** the discovery scan runs and no processes are named "claude"
- **THEN** the system returns an empty list of discovered sessions

### Requirement: Enumerate session files from ~/.claude/projects/
The system SHALL scan the `~/.claude/projects/` directory tree for JSONL session files and read `sessions-index.json` in each project directory to obtain the authoritative project path.

#### Scenario: sessions-index.json exists with project_path
- **WHEN** a project directory contains a `sessions-index.json` with a `project_path` field
- **THEN** the system uses that `project_path` for matching against process CWDs

#### Scenario: sessions-index.json is missing or has no project_path
- **WHEN** a project directory has no `sessions-index.json` or the file lacks a `project_path` field
- **THEN** the system falls back to deriving the project path from the directory name using encoded-path decoding

### Requirement: Match processes to sessions by working directory
The system SHALL match each Claude process to a session by comparing the process CWD against project paths using two strategies in order: direct path match, then encoded-path fallback.

#### Scenario: Direct path match
- **WHEN** a process CWD exactly matches or is a prefix/subdirectory of a `project_path` from `sessions-index.json`
- **THEN** the system considers that project directory's sessions as candidates for the process

#### Scenario: Encoded path fallback
- **WHEN** no direct path match is found and the process CWD, encoded by replacing `/` and `_` with `-`, matches a project directory name
- **THEN** the system considers that project directory's sessions as candidates for the process

#### Scenario: No match found
- **WHEN** a Claude process CWD does not match any project directory by either strategy
- **THEN** the system skips that process and does not create a session for it

### Requirement: Apply temporal constraint to session matching
The system SHALL only match a session to a process if the session file's last-modified time is after the process start time minus a 5-second buffer.

#### Scenario: Session modified after process start
- **WHEN** a candidate session file was last modified after (process_start_time - 5 seconds)
- **THEN** the session is eligible for matching to that process

#### Scenario: Session not modified since before process start
- **WHEN** a candidate session file was last modified before (process_start_time - 5 seconds)
- **THEN** the session is NOT eligible for matching to that process

### Requirement: Deduplicate with one-to-one mapping
The system SHALL sort processes newest-first and ensure each session ID is claimed by at most one process. Once a session is matched to a process, it SHALL NOT be matched to any other process.

#### Scenario: Two processes match the same session
- **WHEN** two Claude processes in the same directory both match the same session file
- **THEN** the newer process claims the session and the older process gets no match for that session

#### Scenario: Each process matches a different session
- **WHEN** multiple Claude processes each match different sessions
- **THEN** each process is paired with its respective session in a one-to-one mapping

### Requirement: Return discovered sessions as Session structs
The system SHALL return each discovered match as a `Session` struct populated with `session_id`, `cwd`, and `transcript_path` (path to the JSONL file). The `tmux_pane` field SHALL be `None` and `permission_mode` SHALL be `None`.

#### Scenario: Successfully discovered session
- **WHEN** a process is matched to a session file
- **THEN** the returned `Session` has `session_id` set to the session ID from the file, `cwd` set to the project path, `transcript_path` set to the JSONL file path, and `tmux_pane` and `permission_mode` set to `None`
