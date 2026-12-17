# Arrow: daemon

The `botsignal start` startup sequence — seeding, background tasks, bind/port resolution, and shutdown.

## Status

**MAPPED** - 2026-08-02. The LLD and 15 EARS specs were drafted from a line-by-line reading of the startup path. Three specs are open gaps, one of which (DAEMON-012) blocks the websocket segment's loopback gate. Spec-to-test verification has not been run.

## References

### HLD
- `docs/high-level-design.md` — the `daemon` (DAEMON) row of the segment table; the rebuild-don't-persist and local-only tenets.

### LLD
- `docs/intent/daemon/daemon-design.md`

### EARS
- `docs/intent/daemon/daemon-specs.md` (15 specs)

### Tests
- `tests/daemon_tests.rs` — port-in-use and graceful-shutdown scenarios, re-implemented against bare tokio rather than driving the real startup path
- `tests/cli_tests.rs` — spawns the real binary and asserts it eventually answers `/status`

### Code
- `src/main.rs` (`Commands::Start`, `shutdown_signal`)
- `src/lib.rs` (`DEFAULT_PORT`, `get_port`, router builders)
- `src/settings.rs` (`get_bind_address`, `check_config_permissions`, `ensure_api_key`)

## Architecture

**Purpose:** Wire the other twelve segments together into a running process: discover what is already on the machine, start the background loops, bind the HTTP listener, and drain cleanly on Ctrl-C.

**Key Components:**
1. Startup sequence (`main.rs`) — seed the session map from process discovery, check platform prerequisites, spawn the reaper and state poller, ensure the API key, gate on config file permissions, bind.
2. Address resolution — port from `BOTSIGNAL_PORT` → `settings.toml` → 3456; bind from `BOTSIGNAL_BIND` → `settings.toml` → `127.0.0.1`.
3. Router construction — `build_authenticated_router`, which supplies the bind address the `/ws` loopback gate is evaluated against.
4. `shutdown_signal()` — the Ctrl-C graceful drain.

## EARS Coverage

| Category | Spec IDs | Implemented | Deferred | Gaps |
|----------|----------|-------------|----------|------|
| Startup sequence | DAEMON-001 to DAEMON-007 | 7 | 0 | 0 |
| Bind address and port | DAEMON-008 to DAEMON-012 | 4 | 0 | 1 |
| Shutdown | DAEMON-013 to DAEMON-015 | 1 | 0 | 2 |

**Summary:** 12 of 15 specs implemented; 3 open gaps; none deferred.

## Key Findings

1. **The router does not know the address it is served on** — `main.rs` resolves the configured bind address and hands it to the TCP listener, but builds the router with `build_authenticated_router`, which hardcodes `127.0.0.1` as the advertised bind address. A daemon configured with `bind = "0.0.0.0"` serves `/ws` on every interface while the handler believes it is loopback-served. This is `DAEMON-012`, and the websocket segment records its dependency on it as `WS-028`.
2. **A serve error panics rather than exits** — `axum::serve(...).await.unwrap()` prints a backtrace, inconsistent with the deliberate `exit(1)` used for every other startup failure (`DAEMON-015`).
3. **Only SIGINT drains** — the graceful path is reachable only from an interactive terminal; SIGTERM, the signal a service manager sends, has no handler (`DAEMON-014`).
4. **The real startup sequence is untested** — `tests/daemon_tests.rs` covers the scenarios by re-implementing them: the port-in-use test asserts that `TcpListener::bind` fails, not that the daemon exits 1, and the shutdown test triggers a `Notify` rather than a signal, so `shutdown_signal()` itself is unexercised. Seeding, prerequisite checking, the permission gate, and the key-generation notice have no coverage at all.
5. **Startup order pays before it validates** — a full process scan runs and two background loops spawn before config permissions are checked, so a misconfigured install pays that cost before exiting.
6. **`check_prerequisites()` runs inside the state mutex**, so a subprocess call executes in the critical section.
7. **`State::default()` spawns the platform poll thread as a construction side effect**, so a thread is running before step 1 completes, with no handle to stop it.
8. **The generated API key goes to stderr**, which lands in log files and journald under a service manager.

## Work Required

### Must Fix
1. DAEMON-012 — construct the router with the address actually bound. Without it the websocket loopback gate is dead code in production and `WS-011` is unreachable.

### Should Fix
2. DAEMON-015 — replace the `unwrap()` on serve with a printed error and a non-zero exit.
3. DAEMON-014 — handle SIGTERM through the same graceful path as SIGINT.
4. Drive the real startup sequence from a test, rather than re-implementing its scenarios against bare tokio.

### Nice to Have
5. Validate config permissions before the process scan and the background loops, so a misconfigured install fails fast.
6. Move `check_prerequisites()` out of the state-mutex critical section.
7. Give the platform poll thread a shutdown handle instead of spawning it detached from `State::default()`.
