## 1. Stale Detection Infrastructure

- [ ] 1.1 Add a `stale_candidates: HashSet<String>` field to `State` in `models.rs` to track session IDs that were detected as stale on the previous sweep
- [ ] 1.2 Add a `check_session_liveness` function in `process_discovery.rs` that takes a list of sessions and running claude processes, returning which session IDs have no matching CWD
- [ ] 1.3 Add a `check_tmux_session_liveness` helper that checks whether a tmux pane ID still exists via `tmux list-panes`

## 2. Reaper Task

- [ ] 2.1 Create a new module `src/reaper.rs` with a `spawn_reaper(state: AppState)` function that starts a tokio task running every 30 seconds
- [ ] 2.2 In the sweep function: enumerate running claude processes, check each tracked session for liveness, apply the two-strike grace period logic (first detection adds to `stale_candidates`, second consecutive detection removes the session)
- [ ] 2.3 Clear sessions from `stale_candidates` if they are found alive on a subsequent sweep
- [ ] 2.4 Log each removal at `info` level with session_id and reason

## 3. Integration

- [ ] 3.1 Register the `reaper` module in `lib.rs`
- [ ] 3.2 Call `reaper::spawn_reaper(state.clone())` in `main.rs` during daemon startup (after initial discovery, before starting the HTTP server)

## 4. Tests

- [ ] 4.1 Unit test `check_session_liveness`: sessions with matching CWD are alive, sessions without are stale
- [ ] 4.2 Unit test grace period logic: first stale detection retains session, second removes it, recovery clears candidate
- [ ] 4.3 Integration test: add a session, verify it gets reaped when no matching process exists (mock process enumeration)
