## 1. Session Model Changes

- [ ] 1.1 Add `branch`, `tmux_session_name`, and `tmux_window_name` as `Option<String>` fields to the `Session` struct in `src/models.rs` with `#[serde(default, skip_serializing_if = "Option::is_none")]`

## 2. Git Branch Resolution

- [ ] 2.1 Add a `resolve_git_branch(cwd: &Path) -> Option<String>` function in `src/process_discovery.rs` that runs `git rev-parse --abbrev-ref HEAD` in the given directory
- [ ] 2.2 Add unit tests for `resolve_git_branch` covering: valid git repo, non-git directory, and nonexistent path

## 3. Enrich Session Creation Paths

- [ ] 3.1 Update `POST /session-add` handler in `src/routes.rs` to call `resolve_tmux_context` and `resolve_git_branch`, populating the three new fields on the Session before storing
- [ ] 3.2 Update `discover_sessions` in `src/process_discovery.rs` to populate `branch` from `resolve_git_branch` using the session's `cwd`
- [ ] 3.3 Update `scan_tmux_panes` in `src/tmux.rs` to call `resolve_tmux_context` for each pane and `resolve_git_branch` for each session's `cwd`, populating the three new fields

## 4. Tests

- [ ] 4.1 Add/update integration tests to verify `/status` response includes `branch`, `tmux_session_name`, and `tmux_window_name` fields
- [ ] 4.2 Add tests for session-add enrichment (mock or real) verifying the new fields are populated
