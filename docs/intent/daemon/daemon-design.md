---
parent: high-level-design
prefix: DAEMON
---

# Daemon

## Context and Current State

This segment owns the process lifecycle of `botsignal start`: everything between the user typing the command and a serving HTTP listener, and everything between a stop signal (SIGINT or SIGTERM) and process exit. It is the only subcommand that does work in-process — the rest of the CLI is thin HTTP clients — so it is where the four mechanisms of the HLD (hooks, pane reading, transcript reading, discovery) are actually assembled into a running system.

The whole sequence is the `Commands::Start` arm of `src/main.rs`, roughly seventy lines, with stop-signal handling and failure reporting in `src/daemon.rs`: build state, seed it from discovery, check platform prerequisites, spawn the two background loops, resolve the API key and gate on config permissions, resolve bind address and port, install the stop-signal handlers, bind, and serve until a stop signal arrives. It owns no data structures of its own; it is ordering, failure handling, and the choice of which builder to hand the router.

Two constants live here in spirit and in `lib.rs` in code: `DEFAULT_PORT = 3456`, and the loopback default bind `127.0.0.1` that `settings::get_bind_address` falls back to. Per the HLD's local-only tenet, both defaults keep a fresh install off the network.

## Startup sequence

The steps run in this fixed order. The ordering is load-bearing in places and incidental in others; both are called out.

| # | Step | Failure behavior |
|---|---|---|
| 1 | `State::default()` — loads settings, constructs the real platform, spawns the platform poll thread | panics on mutex poisoning only |
| 2 | `discover_sessions()` and merge into the session map with `entry().or_insert()` | never stops startup; when the process table cannot be read, discovery retries for about 0.2 seconds, then reports it on stderr; its other failures are silent |
| 3 | `platform.check_prerequisites()` | warnings only; never blocks startup |
| 4 | `spawn_reaper(state)` | — |
| 5 | `spawn_state_poller(state)` | — |
| 6 | `ensure_api_key(config_path)`; print the key to stderr when the config had none | when the config can't be read, parsed or written, prints the error and `exit(1)` (AUTH-026) |
| 7 | `check_config_permissions(config_path)` | prints the error and `exit(1)` |
| 8 | resolve bind address and port; print `botsignal listening on <addr>` to stderr | — |
| 9 | install the SIGINT and SIGTERM handlers | prints the error and `exit(1)` |
| 10 | `TcpListener::bind(addr)`; warn on stderr when the address is not loopback | prints the error and `exit(1)` |
| 11 | `serve_until(...)`, with graceful shutdown on either stop signal | prints the error and `exit(1)` |

Step 2 is the "rebuild, don't persist" tenet in practice: the daemon starts with the machine's real sessions already in the map, so `GET /status` is correct on the first request rather than after the first reaper sweep. The merge uses `or_insert` rather than a plain insert, which is defensive rather than necessary — the map is empty at this point.

Step 3 runs while the state mutex is held, purely because the platform lives inside `State`. The check calls into the OS (the Accessibility trust query on macOS), so a slow or hanging check stalls a lock nothing else is contending for yet. It is a lock held across an OS call, and the only reason it is harmless today is that no request can arrive before step 10.

Steps 4 and 5 are only the spawn responsibility: the reaper's sweep cadence and grace policy belong to the reaper segment, the poller's cycle to session-state. What matters here is that both are started before the listener binds, and that neither is joined or held — they are detached tasks with no shutdown handle. Both sleep before their first iteration (the poller before its first poll, the reaper before its first sweep), so there is a short window after startup in which only discovery-seeded state exists.

Steps 6 and 7 are the security gate, and they run *after* discovery and after both background loops are spawned. A daemon whose config file is group-readable therefore pays a full process scan and starts two background loops before exiting — the checks are late enough to be cosmetically wrong but early enough to matter, since nothing is served before them. The API-key ensure step will create `settings.toml` if it does not exist; the permission check that follows then applies to a file the daemon itself just wrote.

## Bind address and port

The daemon resolves the two halves of its listen address through different paths:

- **Bind address** — `settings::get_bind_address(config_path, None)`, i.e. `BOTSIGNAL_BIND` env, then `bind` in `settings.toml`, then `127.0.0.1`.
- **Port** — `get_port()` in `lib.rs`: `BOTSIGNAL_PORT` env, then `port` in `settings.toml`, then `DEFAULT_PORT` (3456). An unparseable env value logs a warning and returns 3456 *without* consulting the config file.

The precedence rules themselves are the settings segment's contract; the daemon's intent is only that these two resolvers are what decide where it listens, that the resulting address is announced on stderr before the attempt, and that a bind failure — port in use being the common case — is a clean `exit(1)` with the OS error on stderr rather than a panic.

Any address may be bound, but one that is not loopback gets a warning on stderr: other machines may be able to reach the daemon, and the API key and session transcripts travel over plain HTTP. The check looks at the address the listener is bound to rather than the configured text, so a hostname such as `localhost` is judged by what it resolved to. `warn_if_exposed` in `src/daemon.rs` does this.

## Shutdown

SIGINT (Ctrl-C) and SIGTERM (`kill`, `launchctl stop`, any service manager) are equivalent: whichever arrives first prints `Shutting down gracefully...` to stderr and starts the drain. axum stops accepting connections, closes idle ones, lets in-flight requests finish, and the process ends with status 0. The handlers use Unix signals, so the daemon builds only for Unix targets.

Both handlers are installed before the listener binds, so any client that can reach the daemon can also stop it gracefully. A signal that arrives earlier in startup gets the OS default and kills the process, which is harmless because nothing is being served. Failing to install a handler is a startup failure like a failed bind: the error goes to stderr and the process exits 1.

An open event stream is an in-flight request that would never finish on its own. The stop signal handed to axum is therefore wrapped in `event_stream::end_streams_after`, which tells every open stream to end before the drain begins (`event-stream` § How a stream ends).

The drain is limited to 5 seconds from the stop signal. A client that stalls mid-request, or that has stopped reading a response or an event stream, would otherwise hold the process open until it disconnected. When the limit passes, the daemon says on stderr that it gave up on unfinished requests, and carries on as if the drain had finished: whatever follows it at exit still runs, and the status is 0. A further SIGINT or SIGTERM during the drain has no effect.

Work already handed to a blocking thread, such as a transcript read, cannot be cancelled, and the tokio runtime waits for it when it is dropped. The daemon therefore ends by calling `exit`, which does not wait.

Wrapping the stop signal and applying the limit are one function, `serve_until` in `src/daemon.rs`, which returns what `serve` returned, or success when the limit passed.

Once serving ends, whether with success, with an error, or because the limit passed, the daemon prints `Taking down notifications...` to stderr and calls `platform.end_notifications()` before it exits, so no `alerter` process it started outlives it and no notification it is tracking stays on screen (platform § *Ending notifications at exit*). The `exit(1)` paths of steps 6, 7, 9 and 10 make the same call first, since the state poller is already running by then and could have sent a notification. The call goes through a clone of the platform taken from `State` at startup, so it holds no state lock. A daemon that dies by SIGKILL, by a signal it has no handler for, or by a panic skips it; the platform's notification timeout bounds what that leaves behind.

Nothing else is torn down. The reaper task, the poller task, and the platform poll thread are detached and die with the process. Since no state is persisted, there is nothing to flush — the next start rediscovers everything.

If `serve` returns an error, the daemon prints it to stderr and exits 1. axum 0.8 documents that `serve` never returns one (it retries accept errors internally), so this path is a guard on the `io::Result` in its signature rather than a failure seen in practice. Turning a handler-installation or serve result into a message and exit status is a separate function (`report_failure`), so it can be tested without provoking either failure.

## Segment boundaries

- **settings** owns `settings.toml`, the config path resolution, and the precedence resolvers (`CFG-*`). This segment owns only that startup calls them and what it does with the answers.
- **auth** owns key generation, storage, and the bearer middleware (`AUTH-*`), including the 0600 rule itself. This segment owns that the permission check gates startup and that failing it exits before anything is served.
- **discovery** owns how sessions are found, matched, and deduped (`DISC-*`). This segment owns only that discovery seeds the map before serving.
- **reaper** (`REAP-*`) and **session-state** (`SESS-*`) own their loops' cadence, first-run delay, and policy. This segment owns only that both are spawned at startup and outlive it.
- **platform** owns what a prerequisite check inspects and how it warns (`PLAT-*`); this segment owns that it runs at startup and never blocks it.
- **event-stream** owns how open streams end (`STREAM-*`); this segment owns the stop signal that tells them to, and the drain that follows.
- **cli** owns every non-`start` subcommand, including their independent client-side config loading (`CLI-*`).

## Relies on

- The listen address and port come from the settings resolvers (`settings` § Precedence resolvers, CFG-012, CFG-022 to CFG-024). The port from the environment is pinned by the tests in `tests/daemon_shutdown_tests.rs`, which start the daemon on a port they choose; the rest is unpinned.
- Startup obtains the API key, stops when the settings file can't be used, stops when the settings file's permissions are too open, and serves behind the Bearer middleware (`auth` § Key lifecycle, § Bearer middleware, AUTH-008 to AUTH-010, AUTH-012, AUTH-026). Stopping on an unusable file is pinned by `the_daemon_stops_before_serving_and_leaves_the_file_alone` in `tests/unusable_settings_tests.rs`. Use of a stored key is pinned by `sigterm_completes_in_flight_request_and_exits_zero` in `tests/daemon_shutdown_tests.rs`; the rest is unpinned.
- The session map is seeded with the sessions discovery builds (`discovery` § Enrichment of a discovered session, DISC-013). Unpinned.
- Startup goes on when discovery's process listing fails, because discovery then returns an empty result (`discovery` § When the process table cannot be read, DISC-033, DISC-034). Pinned by `daemon_starts_empty_and_says_so_after_a_failed_listing` in `tests/failed_listing_tests.rs`.
- Startup runs the platform's prerequisite check, which reports problems without failing (`platform` § The Platform trait and compile-time selection, PLAT-007). Unpinned.
- The reaper is spawned before the listener binds, counting on it to wait before its first sweep (`reaper` § The sweep and the two-strike grace period, REAP-002). Unpinned.
- The state poller is spawned at the same point, counting on it to wait before its first poll (`session-state` § The state poller, SESS-018). Unpinned.
- Open event streams end when the stop signal passes through the wrapper event-stream provides, so they do not hold up the drain (`event-stream` § How a stream ends). Pinned by `open_event_stream_does_not_delay_exit` in `tests/daemon_shutdown_tests.rs`.

## Decisions & Alternatives

| Decision | Chosen | Alternatives Considered | Rationale |
|----------|--------|------------------------|-----------|
| Default bind | `127.0.0.1`, configurable | Bind all interfaces; loopback only, no override | The HLD's local-only tenet: loopback by default, and the override exists but leaves the user responsible. |
| Non-loopback bind | Allowed, with a warning on stderr at startup | Refuse it; require a second setting to confirm it; allow it silently | It is an explicit choice by the user, so refusing it or asking twice adds only friction. Silence would hide that the key and transcripts are now readable on the network. |
| Default port | 3456, env > config > default | Ephemeral port plus a discovery file | [inferred] Clients (hooks, curl, dashboards) need a fixed address they can hardcode; a well-known port avoids a rendezvous mechanism. |
| Seed state by discovery before serving | Discovery runs at startup, results merged into an empty map | Start empty and let the reaper/poller fill in; persist the previous run's map | Rebuild-don't-persist: `/status` should be correct on the first request after a restart, and a persisted map would outlive the processes it describes. |
| Startup failure handling | `exit(1)` with a stderr message for permission, signal-handler, bind, and serve failures | Retry the bind; fall back to another port | [inferred] A daemon on an unexpected port is worse than no daemon — clients would silently fail to reach it. Failing loudly keeps the address contract. |
| Stop signals | SIGINT and SIGTERM share one graceful path | SIGINT only; exit immediately on SIGTERM | Service managers and `kill` send SIGTERM, and a routine stop from either should not truncate responses. |
| When handlers are installed | Before the listener binds, failure exits 1 | Lazily, when the server first polls its shutdown future | Lazy installation leaves a window in which the daemon answers requests but a stop signal kills it, and an installation failure would surface only as a panic in a task axum spawns. |
| Notifications at exit | Every exit after startup step 5 first calls `end_notifications` | Rely on process exit; only the graceful path | Process exit kills no child processes, so each waiting `alerter` would outlive the daemon and keep leaking memory. The `exit(1)` paths after step 5 run with the state poller live, so they can have notifications pending too. |
| Limit on the drain | 5 seconds, then exit with status 0 | No limit; exit on a second stop signal | Requests take well under a second, so 5 seconds costs only clients that have stalled. Without a limit one suspended client blocks the exit and everything that runs after the drain. Relying on a second signal leaves service managers, which send one, waiting for their own timeout. |
| Background loops are detached | `tokio::spawn`, no handles retained | Keep `JoinHandle`s and abort on shutdown | [inferred] Both loops only touch in-memory state; process exit is a complete teardown, so join handles would add lifecycle code with no observable benefit. |
| Prerequisite check never blocks startup | Warn and continue | Exit when Accessibility permission is not granted or the platform is unsupported | Missing prerequisites degrade only notifications and click-to-focus; the rest of the daemon is still useful, so a hard failure would be disproportionate. |
| API key auto-generated at startup | `ensure_api_key` generates and persists when absent, printing the key to stderr | Require `botsignal keygen` before first start | [inferred] First-run friction: `botsignal start` should work on a fresh machine, and the key is only useful to someone who can already read the config file. |

## Open Questions & Future Decisions

1. **Should the permission and key checks move ahead of discovery?** Doing the cheap config validation first would fail fast, but it would also mean the API key is created before the platform and discovery layers have proven they work. The current order is not obviously wrong, just unconsidered.

## Technical Debt & Inconsistencies

- `check_prerequisites()` is called while holding the state mutex, so an OS call runs inside the critical section.
- Startup order does a full process scan and spawns two background loops before validating config permissions, so a misconfigured install pays that cost before exiting.
- Tests drive the real binary only for "it eventually answers `/status`" (`tests/cli_tests.rs`) and for shutdown (`tests/daemon_shutdown_tests.rs`). `tests/daemon_tests.rs` covers other *scenarios* by re-implementing them against bare tokio and `build_router`: the port-in-use test asserts that `TcpListener::bind` fails, not that the daemon exits 1. Handler-installation and serve failures cannot be provoked from outside, so only the function that reports them is tested, not its call sites. Seeding, prerequisite checking, the permission gate, and the key-generation notice have no coverage at all.
- The generated API key is printed to stderr, which lands in log files for anyone running the daemon under a service manager.
- `State::default()` spawns the platform poll thread as a side effect of construction, so the daemon has a running thread before step 1 finishes and no way to stop it.

## Behavioral Quirks

- **Startup is silent about what it discovered.** Unless the process table could not be read, the only startup output is the listening address (and the API key on first run); a machine with ten pre-existing sessions and one with none look identical on stderr.
- **The daemon writes its own config on first start.** `ensure_api_key` creates `settings.toml` when absent, so a "read-only" startup is not read-only — and the permission gate immediately afterwards is checking a file the daemon just created.
- **A stale `settings.toml` mode stops the daemon, not the CLI.** The 0600 gate runs only in `start`; hook subcommands call `ensure_api_key` without it, so they keep working against a world-readable config.
- **Only the first stop signal counts.** Pressing Ctrl-C again, or sending `kill` again, does not shorten the drain's 5 seconds.
- **There is a quiet window right after bind.** The listener accepts requests immediately, but the poller's first pass and the reaper's first sweep are both still pending, so for the first few seconds the map holds exactly what discovery found — including sessions that died moments before startup.

## References

- `daemon-specs.md` — this segment's EARS specs (`DAEMON-*`).
- `docs/intent/settings/`, `docs/intent/auth/`, `docs/intent/discovery/`, `docs/intent/reaper/`, `docs/intent/session-state/`, `docs/intent/event-stream/` — the segments startup wires together.
- `docs/high-level-design.md` — tenets (rebuild-don't-persist; local-only by default).
- `src/main.rs` (`Commands::Start`), `src/daemon.rs` (`StopSignals`, `warn_if_exposed`, `serve_until`, `report_failure`, `end_notifications`), `src/lib.rs` (`DEFAULT_PORT`, `get_port`, router builders), `src/settings.rs` (`get_bind_address`, `check_config_permissions`, `ensure_api_key`).
- `README.md` — Quick Start.
