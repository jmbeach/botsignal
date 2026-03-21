## 1. Remove scan_tmux_panes from startup

- [x] 1.1 Remove the `scan_tmux_panes()` call and its session-insertion loop from `src/main.rs` startup sequence (~lines 79-97)
- [x] 1.2 Verify `discover_sessions()` is still called and its results are inserted into shared state

## 2. Remove scan_tmux_panes implementation

- [x] 2.1 Remove the `scan_tmux_panes()` function from `src/tmux.rs` (~lines 632-686)
- [x] 2.2 Check if `resolve_tmux_context()` is used by any other caller; if not, remove it too
- [x] 2.3 Remove the `pub` export of `scan_tmux_panes` from the module (if exported)

## 3. Remove associated tests

- [x] 3.1 Remove `tmux_pane_parsing_detects_claude_sessions` test from `tests/daemon_tests.rs` (~lines 112-149)
- [x] 3.2 Remove `tmux_not_available_returns_empty_vec` test from `tests/daemon_tests.rs` (~lines 157-165)
- [x] 3.3 Remove `no_claude_panes_returns_empty_list` test from `tests/daemon_tests.rs` (~lines 173-207)

## 4. Verify

- [x] 4.1 Run `cargo build` to confirm no compilation errors from removed references
- [x] 4.2 Run `cargo test` to confirm all remaining tests pass
- [x] 4.3 Manually verify that `build_pane_pid_map()` is still intact and referenced by `discover_sessions()`
