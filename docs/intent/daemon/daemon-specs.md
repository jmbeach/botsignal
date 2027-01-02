---
parent: high-level-design
prefix: DAEMON
---

# Daemon — EARS Specs

## Startup sequence

- [x] **DAEMON-001**: When the user runs `botsignal start`, the system shall seed its session map by running process discovery before the HTTP listener is bound, so pre-existing Claude Code sessions appear in the first `GET /status`.
- [x] **DAEMON-002**: When `botsignal start` seeds discovered sessions, the system shall keep any session already present in the map rather than overwriting it.
- [x] **DAEMON-003**: When `botsignal start` runs, the system shall invoke the platform prerequisite check and shall continue startup regardless of its outcome.
- [x] **DAEMON-004**: When `botsignal start` runs, the system shall spawn the reaper background task and the state-poller background task before binding the HTTP listener, and shall leave both running for the lifetime of the process.
- [x] **DAEMON-005**: When `botsignal start` runs and the settings file holds no API key, the system shall generate and persist one and shall print the generated key to stderr.
- [x] **DAEMON-006**: If the settings file is readable by group or others when `botsignal start` runs, then the system shall print the error to stderr and exit with a non-zero status without binding the HTTP listener.
- [x] **DAEMON-007**: When `botsignal start` serves the HTTP API, the system shall serve the authenticated router, so every REST endpoint is subject to bearer-token authentication.

## Bind address and port

- [x] **DAEMON-008**: When `botsignal start` runs with no bind address or port configured, the system shall listen on `127.0.0.1:3456`.
- [x] **DAEMON-009**: When `botsignal start` runs, the system shall take its listen port from the resolved port setting (`BOTSIGNAL_PORT` env, then `port` in `settings.toml`, then 3456) and its listen address from the resolved bind setting (`BOTSIGNAL_BIND` env, then `bind` in `settings.toml`, then `127.0.0.1`).
- [x] **DAEMON-010**: When `botsignal start` has resolved its listen address, the system shall print that address to stderr before attempting to bind.
- [x] **DAEMON-011**: If `botsignal start` cannot bind the resolved address — because the port is already in use or the address is unavailable — then the system shall print the error to stderr and exit with a non-zero status.
- [x] **DAEMON-024**: When `botsignal start` has bound a listen address that is not a loopback address, the system shall print a warning to stderr that names the address and says that other machines may be able to reach the daemon and that the API key and session transcripts are sent unencrypted.

## Shutdown

- [x] **DAEMON-013**: When the daemon receives SIGINT (Ctrl-C), the system shall stop accepting new connections, complete in-flight requests within the limit of `DAEMON-022`, and exit with status 0.
- [x] **DAEMON-014**: When the daemon receives SIGTERM, the system shall shut down by the same graceful path as SIGINT (`DAEMON-013`).
- [x] **DAEMON-015**: If the HTTP server terminates with an error while serving, then the system shall print the error to stderr and exit with a non-zero status rather than panicking.
- [x] **DAEMON-016**: If `botsignal start` cannot install a stop-signal handler (SIGINT or SIGTERM), then the system shall print the error to stderr and exit with a non-zero status without binding the HTTP listener.
- [x] **DAEMON-017**: When `botsignal start` runs, the system shall install its stop-signal handlers (SIGINT and SIGTERM) before binding the HTTP listener, so a stop signal received at any time while the daemon is reachable takes the graceful path (`DAEMON-013`).
- [x] **DAEMON-018**: When the daemon receives a stop signal, the system shall tell open event streams to end (STREAM-040) before it starts waiting for in-flight requests, and shall count a stream that has not ended as an unfinished request (`DAEMON-022`).
- [x] **DAEMON-019**: When serving ends, whether with success, with an error, or because the limit of `DAEMON-022` passed, the system shall end the platform's notifications (`DAEMON-021`) before the process exits.
- [x] **DAEMON-020**: If `botsignal start` exits with status 1 because the API key cannot be read from or stored in the config file (AUTH-026), the config file's permissions are too open, a stop-signal handler cannot be installed, or the listener cannot bind, then the system shall end the platform's notifications (`DAEMON-021`) before the process exits.
- [x] **DAEMON-021**: When the daemon ends the platform's notifications, the system shall print `Taking down notifications...` to stderr and then call `end_notifications` on the platform.
- [x] **DAEMON-022**: If requests are still unfinished 5 seconds after the daemon received a stop signal, then the system shall stop waiting for them, print to stderr that it did so, and go on to exit with status 0.
- [x] **DAEMON-023**: When the wait for in-flight requests is over, whether they finished or the limit of `DAEMON-022` passed, the system shall exit without waiting for work still running on blocking threads.
