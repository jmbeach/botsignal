## 1. Logging in process_discovery.rs

- [x] 1.1 In `enumerate_claude_processes()`, add a `debug` log after collecting results showing the count of processes found and each process's CWD
- [x] 1.2 Add a `debug` log when the returned list is empty, explicitly noting no claude processes were discovered

## 2. Logging in reaper.rs

- [x] 2.1 In `check_session_liveness()`, log the full set of process CWDs being used for comparison at `debug` level
- [x] 2.2 In `check_session_liveness()`, for each session log the session_id, its CWD, and whether it matched a process CWD (alive) or not (stale candidate)
- [x] 2.3 In `run_sweep()`, after computing stale/remove sets, log a sweep summary: sessions checked, new stale candidates, sessions removed

## 3. Verify

- [x] 3.1 Run `RUST_LOG=botsignal=debug cargo run` and confirm debug lines appear in the reaper output
- [x] 3.2 Check that existing tests still pass (`cargo test`)
