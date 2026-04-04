## 1. Platform Trait: Add `resolve_process_cwd`

- [ ] 1.1 Add `fn resolve_process_cwd(&self, pid: u32) -> Option<String>` to the `Platform` trait in `src/platform/mod.rs`
- [ ] 1.2 Implement on `LinuxPlatform`: use `std::fs::read_link(format!("/proc/{}/cwd", pid))`
- [ ] 1.3 Implement on `MacPlatform`: use `sysinfo` internally (same mechanism as today, moved into the platform)
- [ ] 1.4 Implement on `NoopPlatform`: return `None`

## 2. ProcessInfo CWD Type Change

- [ ] 2.1 Change `ProcessInfo.cwd` from `String` to `Option<String>` in `src/process_discovery.rs`
- [ ] 2.2 Update `enumerate_claude_processes()` to accept `&dyn Platform`, remove sysinfo `.with_cwd()`, and call `platform.resolve_process_cwd(pid)` as the sole CWD source
- [ ] 2.3 Add `tracing::warn!` log when CWD resolution returns `None` for a process

## 3. Fix Callers

- [ ] 3.1 Update `discover_sessions_with_processes()` to handle `Option<String>` CWD (skip session matching for processes with `None` CWD)
- [ ] 3.2 Update `check_session_liveness()` in `src/reaper.rs` to handle `Option<String>` CWDs — processes with `None` CWD simply don't match any session
- [ ] 3.3 Update all call sites of `enumerate_claude_processes()` to pass the platform reference

## 4. Tests

- [ ] 4.1 Update existing `ProcessInfo` construction in `tests/reaper_tests.rs` to use `cwd: Some(...)`
- [ ] 4.2 Add reaper test: processes with `None` CWD don't match any session (session still gets reaped if no other process matches)
- [ ] 4.3 Update any process discovery tests for the new `Option<String>` type
- [ ] 4.4 Verify all existing tests pass with the type change
