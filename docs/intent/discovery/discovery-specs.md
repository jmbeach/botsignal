---
parent: high-level-design
prefix: DISC
---

# Discovery — EARS Specs

## Process enumeration

- [x] **DISC-001**: When enumerating running Claude sessions, the system shall inspect the OS process table and treat a process as a Claude CLI process if its executable filename is `claude` or, failing that, if its kernel process name is `claude`.
- [x] **DISC-002**: When enumerating Claude processes, the system shall record each process's pid, parent pid, working directory, and start time, and shall skip any process whose working directory cannot be read.
- [x] **DISC-003**: When enumerating Claude processes, the system shall drop any Claude process whose parent process is also a Claude process.
- [x] **DISC-026**: When asked for the Claude process that the current process runs under, the system shall find the nearest Claude process (by the test in DISC-001) within 20 ancestors, continue upward without a depth limit while the parent is also a Claude process, and return the pid of the last one reached.
- [x] **DISC-027**: If no Claude process is found within 20 ancestors of the current process, or an ancestor cannot be read before one is found, then the lookup for the Claude process that the current process runs under shall return null.
- [x] **DISC-030**: When enumerating Claude processes, the system shall treat the process listing as failed if the listing does not contain the current process, and as successful otherwise, including when it contains no Claude process.
- [x] **DISC-031**: If the process listing for a Claude-process enumeration failed (DISC-030), then the enumeration shall return a result that its caller can tell apart from a successful enumeration that found no Claude processes.
- [x] **DISC-032**: If the process listing for a Claude-process enumeration failed (DISC-030), then the enumeration shall emit one `debug`-level log stating that the process table could not be read, and shall not log that no Claude processes were found.

## Session file enumeration

- [x] **DISC-004**: When enumerating session files, the system shall scan each immediate subdirectory of `~/.claude/projects` and record one entry per `*.jsonl` file, taking the session id from the filename without its `.jsonl` extension.
- [x] **DISC-005**: When enumerating session files, the system shall take a project directory's project path from the `project_path` field of its `sessions-index.json`, and shall fall back to the directory's own name when that file is missing, unparseable, or lacks the field.

## Matching a process to a transcript

- [x] **DISC-006**: When matching a Claude process to project paths, the system shall match a project path whose value equals the process's working directory exactly, or which the working directory extends with a remainder beginning with `/`.
- [x] **DISC-007**: When direct project-path matching yields no match for a Claude process, the system shall fall back to comparing each `~/.claude/projects` directory name against the process's working directory encoded by replacing every `/` and `_` with `-`, and shall take the transcripts of every directory that compares equal.
- [x] **DISC-008**: When narrowing a Claude process's candidate transcripts, the system shall keep only those whose modification time is strictly later than the process's start time minus 5 seconds.

## Deduplication

- [x] **DISC-009**: When several Claude processes have candidate transcripts, the system shall consider processes in order of most recent start time first and assign each process its most recently modified candidate transcript that no earlier-considered process has already been assigned.
- [x] **DISC-010**: If a Claude process is left with no unassigned candidate transcript after deduplication, then the system shall omit that process from the discovery result.

## Discovery result

- [x] **DISC-011**: When the daemon detects sessions at startup, the system shall use process-and-session-file discovery as the sole mechanism and shall not identify sessions by matching the tmux `pane_current_command` string.
- [x] **DISC-012**: When no Claude process is running, when `HOME` is unset, or when `~/.claude/projects` does not exist, the system shall return an empty discovery result.
- [x] **DISC-033**: If the process listing for startup discovery failed (DISC-030), then the system shall list processes again, up to two more times and 100 ms after each failure, continue with the first listing that succeeds, and return an empty discovery result if all three fail.
- [x] **DISC-034**: If all three process listings for startup discovery failed (DISC-033), then the system shall write one message to stderr, regardless of log-level configuration, stating that the process table could not be read and that sessions already running will not be listed until their `SessionStart` hook fires again.
- [x] **DISC-013**: When building a session from a matched process and transcript, the system shall set `session_id` from the transcript filename, `transcript_path` to the matched transcript, and `cwd` to the process's working directory, and shall leave `last_lines` absent and set `pinned` to false.
- [x] **DISC-028**: When building a discovered session from a Claude process that shares no candidate transcript, as narrowed by DISC-008, with any other Claude process enumerated per DISC-001 to DISC-003, the system shall set the session's `pid` to that process's pid.
- [x] **DISC-029**: When building a discovered session from a Claude process that shares at least one candidate transcript, as narrowed by DISC-008, with another Claude process enumerated per DISC-001 to DISC-003, the system shall set the session's `pid` to null.
- [x] **DISC-014**: When building a discovered session, the system shall set `tmux_pane` to the tmux pane whose shell pid equals the Claude process's parent pid, and to null when no pane matches.
- [x] **DISC-015**: When a discovered session has a tmux pane, the system shall populate `tmux_session_name` and `tmux_window_name` by resolving that pane's tmux context, and shall leave both null otherwise.
- [x] **DISC-016**: When a discovered session has a tmux pane, the system shall set its `terminal_app` to the literal `"tmux"`; otherwise the system shall set `terminal_app` from environment-variable terminal detection, which may be null.
- [x] **DISC-017**: When building a discovered session, the system shall set `branch` by resolving the git branch of the process's working directory and `permission_mode` from the same pane reading that sets its `current_state` (SESS-011) when the reading reports a permission mode (PANE-020), leaving it null otherwise.
- [x] **DISC-018**: When building a discovered session, the system shall set `last_updated` to the transcript file's modification time in RFC 3339 form, and to null when that modification time cannot be read.

## Git branch resolution

- [x] **DISC-019**: When resolving the git branch for a working directory, the system shall run `git rev-parse --abbrev-ref HEAD` in that directory and return its trimmed output, including the literal `HEAD` for a detached head.
- [x] **DISC-020**: If git cannot be run, exits non-zero, or produces empty output for a working directory, then the system shall resolve that directory's git branch to null.

## Terminal detection from the environment

- [x] **DISC-021**: When detecting the terminal from environment variables, the system shall check the terminal-specific variables in the order `GHOSTTY_RESOURCES_DIR` → Ghostty, `ALACRITTY_LOG` or `ALACRITTY_SOCKET` → Alacritty, `KITTY_PID` or `KITTY_WINDOW_ID` → kitty, `WEZTERM_EXECUTABLE` or `WEZTERM_PANE` → WezTerm, returning on the first that is set.
- [x] **DISC-022**: When no terminal-specific environment variable is set, the system shall detect the terminal from `TERM_PROGRAM`, mapping `iTerm.app` to `iTerm2`, `WarpTerminal` to `Warp`, `Hyper` to `Hyper`, `Apple_Terminal` to `Terminal`, `ghostty` to `Ghostty`, and `Alacritty` to `Alacritty`.
- [x] **DISC-023**: If neither a terminal-specific environment variable is set nor `TERM_PROGRAM` holds a recognized value, then environment-based terminal detection shall return null.

## Terminal detection by process tree

- [x] **DISC-024**: When environment-based terminal detection returns null, the system shall walk up to 20 ancestors of the current process and return the terminal whose lowercased process name matches one of `ghostty`, `iterm2`, `terminal`, `alacritty`, `kitty`, `wezterm-gui`, `wezterm`, `hyper`, or `warp`, checked in that order.
- [x] **DISC-025**: If the process-tree walk reaches a process whose entry or parent cannot be read, or exhausts 20 ancestors without a match, then terminal auto-detection shall return null.
