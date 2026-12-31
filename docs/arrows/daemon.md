# Arrow: daemon

The `botsignal start` startup sequence — seeding, background tasks, bind/port resolution, and shutdown.

## Status

**MAPPED** - 2026-12-23. The LLD and EARS specs were drafted from a line-by-line reading of the startup path. All 23 specs are implemented. Spec-to-test verification has not been run.

## References

### HLD
- `docs/high-level-design.md` — the `daemon` (DAEMON) row of the segment table; the rebuild-don't-persist and local-only tenets.

### LLD
- `docs/intent/daemon/daemon-design.md`

### EARS
- `docs/intent/daemon/daemon-specs.md` (23 specs)

### Tests
- `tests/daemon_shutdown_tests.rs` — stops the real binary with real signals and failed startups, checking that notifications are taken down; covers the non-loopback warning; also covers the failure-reporting and notification-ending functions
- `tests/daemon_tests.rs` — startup and port-in-use scenarios, re-implemented against bare tokio rather than driving the real startup path
- `tests/cli_tests.rs` — spawns the real binary and asserts it eventually answers `/status`

### Code
- `src/main.rs` (`Commands::Start`)
- `src/daemon.rs` (`StopSignals`, `warn_if_exposed`, `serve_until`, `report_failure`, `end_notifications`)
- `src/lib.rs` (`DEFAULT_PORT`, `get_port`, router builders)
- `src/settings.rs` (`get_bind_address`, `check_config_permissions`, `ensure_api_key`)

## Architecture

**Purpose:** Wire the other thirteen segments together into a running process: discover what is already on the machine, start the background loops, bind the HTTP listener, and drain cleanly on SIGINT or SIGTERM.

**Key Components:**
1. Startup sequence (`main.rs`) — seed the session map from process discovery, check platform prerequisites, spawn the reaper and state poller, ensure the API key, gate on config file permissions, bind.
2. Address resolution — port from `BOTSIGNAL_PORT` → `settings.toml` → 3456; bind from `BOTSIGNAL_BIND` → `settings.toml` → `127.0.0.1`. A bind that is not loopback is warned about on stderr.
3. Router construction — `build_authenticated_router`, every endpoint behind the Bearer check.
4. `StopSignals` — SIGINT and SIGTERM handlers, installed before the bind, that start the graceful drain.
5. `serve_until` (`src/daemon.rs`) — serves until a stop signal, ends the event streams, and gives unfinished requests 5 seconds.

## EARS Coverage

| Category | Spec IDs | Implemented | Deferred | Gaps |
|----------|----------|-------------|----------|------|
| Startup sequence | DAEMON-001 to DAEMON-007 | 7 | 0 | 0 |
| Bind address and port | DAEMON-008 to DAEMON-011, DAEMON-024 | 5 | 0 | 0 |
| Shutdown | DAEMON-013 to DAEMON-023 | 11 | 0 | 0 |

**Summary:** 23 of 23 specs implemented; none deferred.

## Key Findings

1. **Most of the startup sequence is untested** — `tests/daemon_tests.rs` covers its scenarios by re-implementing them: the port-in-use test asserts that `TcpListener::bind` fails, not that the daemon exits 1. Seeding, prerequisite checking, the permission gate, and the key-generation notice have no coverage at all. Shutdown is tested against the real binary, except that handler-installation and serve failures cannot be provoked, so only `report_failure` is tested and not its call sites.
2. **Startup order pays before it validates** — a full process scan runs and two background loops spawn before config permissions are checked, so a misconfigured install pays that cost before exiting.
3. **`check_prerequisites()` runs inside the state mutex**, so a subprocess call executes in the critical section.
4. **`State::default()` spawns the platform poll thread as a construction side effect**, so a thread is running before step 1 completes, with no handle to stop it.
5. **The generated API key goes to stderr**, which lands in log files under a service manager.

## Work Required

### Should Fix
1. Drive the real startup sequence from a test, rather than re-implementing its scenarios against bare tokio.

### Nice to Have
2. Validate config permissions before the process scan and the background loops, so a misconfigured install fails fast.
3. Move `check_prerequisites()` out of the state-mutex critical section.
4. Give the platform poll thread a shutdown handle instead of spawning it detached from `State::default()`.
