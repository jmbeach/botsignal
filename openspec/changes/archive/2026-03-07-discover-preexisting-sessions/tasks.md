## 1. Dependencies

- [ ] 1.1 Add `sysinfo` crate to `Cargo.toml` dependencies

## 2. Core Discovery Module

- [ ] 2.1 Create `src/process_discovery.rs` with a public `discover_sessions()` function that returns `Vec<Session>`
- [ ] 2.2 Implement process enumeration: use `sysinfo` to find all running processes named "claude", collecting PID, CWD, and start time
- [ ] 2.3 Implement session file enumeration: scan `~/.claude/projects/` for project directories, read `sessions-index.json` to get `project_path`, and list JSONL session files
- [ ] 2.4 Implement direct path matching: compare process CWD against `project_path` from `sessions-index.json` (exact or prefix match)
- [ ] 2.5 Implement encoded-path fallback: encode process CWD (replacing `/` and `_` with `-`) and compare against project directory name
- [ ] 2.6 Implement temporal filtering: only match sessions whose file modification time is after (process_start_time - 5 seconds)
- [ ] 2.7 Implement deduplication: sort processes newest-first, track claimed session IDs in a HashSet, ensure one-to-one mapping
- [ ] 2.8 Register the module in `src/lib.rs`

## 3. Startup Integration

- [ ] 3.1 Call `process_discovery::discover_sessions()` in `main.rs` startup and merge results into daemon state
- [ ] 3.2 Handle overlap: when a process-discovered session has the same tmux pane as a tmux-scanned session, prefer the process-discovered one (it has real metadata)

## 4. Tests

- [ ] 4.1 Test: no Claude processes running returns empty vec
- [ ] 4.2 Test: session file enumeration correctly reads sessions-index.json and lists JSONL files
- [ ] 4.3 Test: direct path matching works for exact and prefix matches
- [ ] 4.4 Test: encoded-path fallback correctly encodes CWDs and matches directory names
- [ ] 4.5 Test: temporal filtering excludes stale sessions and includes recent ones
- [ ] 4.6 Test: deduplication assigns each session to at most one process (newest wins)

## 5. Documentation

- [ ] 5.1 Update README or project docs to describe the process discovery feature and how pre-existing sessions are detected at startup
