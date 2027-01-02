---
parent: high-level-design
prefix: CLI
---

# CLI

## Context and Current State

`botsignal` ships as a single binary that is two things at once: the daemon (`botsignal start`) and the family of thin HTTP clients that Claude Code hooks shell out to. This segment owns the second half — the subcommand surface, how each hook subcommand turns the JSON Claude Code pipes to its stdin into a daemon request, and how a one-shot client process finds the daemon and authenticates to it.

The design follows from the HLD decision that hooks call a thin CLI rather than curling the API directly: stdin parsing, tmux-pane capture, payload normalization, and API-key handling all live in one binary, so a user's `settings.json` needs only one short command per hook event and payload-format changes never require users to re-edit hook config.

Implementation lives in `src/main.rs` (clap definitions, the client subcommand bodies, `load_client_config`, `send_to_daemon`, `post_to_daemon`, `navigate`) and `src/lib.rs` (`build_notify_request`, `truncate_message`, `get_port`). Every client subcommand is a one-shot process: resolve config, read stdin to EOF, build a request struct, POST it, check the response status, exit.

## Subcommand surface

| Subcommand | Argument | Hook event it serves | What it sends |
|---|---|---|---|
| `start` | — | — | Nothing; runs the daemon in-process |
| `session-add` | `[tmux_pane]` | `SessionStart` | `SessionAddRequest` → `POST /session-add` |
| `session-remove` | `[tmux_pane]` (ignored) | `SessionEnd` | `SessionRemoveRequest` → `POST /session-remove` |
| `notify` | `[tmux_pane]` | `Notification`, `Stop`, `PreToolUse` (AskUserQuestion) | `NotifyRequest` → `POST /notify` |
| `state-active` | `[tmux_pane]` (ignored) | `UserPromptSubmit`, `PostToolUse` (AskUserQuestion) | `StateUpdateRequest { state: "active" }` → `POST /state-update` |
| `navigate` | `--session-id <id>` | — (operator/tooling) | `{"session_id": …}` → `POST /navigate` |
| `keygen` | — | — | Nothing; rotates the key in `settings.toml` |
| `debug get-claude-processes` | — | — | Nothing; prints a process dump |

The pane argument is positional and optional because hook commands are written as `botsignal notify $TMUX_PANE`: inside tmux the shell expands it to `%42`, and outside tmux it expands to nothing. One command string therefore works in both environments.

### The intended hook wiring

Three subcommands cover seven hook events, because several events collapse onto the same daemon effect. `notify` is deliberately the busiest: it absorbs `Notification` (permission prompts and idle prompts), `Stop` (Claude finished a response), and `PreToolUse` filtered to `AskUserQuestion` (Claude is about to ask something) — three payload shapes that all become "tell the user, and move the session's state accordingly". `state-active` covers both ends of the return-to-work path: `UserPromptSubmit` when the user types, and `PostToolUse`/`AskUserQuestion` when the user answers a question. `PreToolUse` and `PostToolUse` must carry `"matcher": "AskUserQuestion"` in hook config; without it every tool call in the session would produce a notification.

The daemon must already be running when a hook fires — a hook subcommand that cannot reach it, or whose request it rejects, prints an error and exits 1, which Claude Code surfaces as a failed hook.

## Hook payload normalization

`session-add`, `session-remove`, and `state-active` deserialize stdin straight into `HookPayload` (`session_id` required; `transcript_path`, `cwd`, `permission_mode`, `source` optional) and copy the fields they need. `notify` cannot do that, because the three hook events it serves have three different shapes and none of them is a `NotifyRequest`. `build_notify_request` maps a raw `serde_json::Value` to `Option<NotifyRequest>` by branching on `hook_event_name`:

| `hook_event_name` | Title | Message | `notification_type` |
|---|---|---|---|
| `Stop` | `"Claude finished"` | `last_assistant_message` truncated to 200 chars, or `"Task completed"` | `Some("stop")` |
| `PreToolUse`, `tool_name == "AskUserQuestion"` | `"Q: {question}"` truncated to 80 chars, or `"Claude has a question"` | question truncated to 200 chars, or `"Claude has a question"` | `None` |
| `PreToolUse`, any other tool | — | — | returns `None`; nothing is sent |
| anything else (including `Notification`) | taken from the payload verbatim | taken from the payload verbatim | taken from the payload verbatim |

The fallthrough arm is a plain `serde_json::from_value::<NotifyRequest>` — the `Notification` hook payload already carries `session_id`, `title`, `message`, and `notification_type`, so no reshaping is needed and unknown `notification_type` values pass through untouched for the daemon to interpret.

The two truncation limits are different on purpose: 80 characters is a notification *title* budget (Notification Center elides beyond roughly that), 200 is a body budget. `truncate_message` counts characters rather than bytes so a multibyte question is never cut mid-codepoint, and replaces the tail with `...` so the result never exceeds the limit.

Only after `build_notify_request` returns does the CLI attach the pane: `req.tmux_pane = tmux_pane`. The pane is a property of where the hook ran, not of the payload, so it is never read out of stdin.

## Reaching the daemon

Every client subcommand starts with `load_client_config()`, which returns `(api_key, bind_addr)`, and then calls `get_port()`. The three values compose into `http://{bind}:{port}{path}` with an `Authorization: Bearer {api_key}` header.

- **Port** — `BOTSIGNAL_PORT` if set, else `port` in `settings.toml`, else `3456`. An unparseable env value warns to stderr and yields the default; it does *not* fall through to the config file.
- **Bind** — `BOTSIGNAL_BIND` if set and non-empty, else `bind` in `settings.toml`, else `127.0.0.1`.
- **API key** — `BOTSIGNAL_API_KEY` if set and non-empty, else `ensure_api_key(config_path)`, which returns the stored key or generates and persists one.

The request goes straight to that address. The daemon runs on the same machine as its clients, so the client ignores every proxy setting, whether from `HTTP_PROXY` and its relatives or from the operating system. Through a proxy, the API key would be handed to the proxy, and the proxy's own `502` or `403` would be reported as the daemon's answer.

The client waits at most 5 seconds for the daemon's answer, counted from the start of the connection attempt. Claude Code waits for its hooks, so without a limit a daemon that accepts connections but never answers would stall the session it monitors. The limit covers only the request, not reading stdin or resolving configuration.

Because the client and the daemon read the same three resolvers from the same environment and file, a hook subcommand lands on the running daemon without any per-hook configuration. The cost is that `ensure_api_key` is a *writing* resolver: a hook subcommand run before the daemon has ever started will create `~/.config/botsignal/settings.toml` and a key as a side effect (see Behavioral Quirks).

`session-add` additionally resolves the terminal app to record alongside the session. When a pane argument is present it sends the literal `"tmux"` — a sentinel meaning "this session lives in a tmux pane, ask the daemon's own terminal default when you need a real app name". When there is no pane, it auto-detects the terminal and falls back to the configured one when detection finds nothing (`CFG-014`), because outside tmux the terminal app is the only handle a notification click has.

`session-add` also sends the pid of the Claude process it runs under, found by climbing its own process ancestors. The hook payload does not name that process, and only the hook's side of the connection can see it. When no Claude ancestor is found, as when a person runs the command from a plain shell, the request carries no pid and registration proceeds; this is not an error.

It also passes on the payload's `source`, which says how the session started, exactly as Claude Code wrote it. The pid cannot always tell a session that continues in the same process from a new Claude started inside it; `source` can.

## Exit codes and error reporting

All errors are written to stderr with an `Error: ` prefix; apart from log output, nothing diagnostic goes to stdout, which is reserved for `keygen`'s key and the debug dump. A client subcommand exits 1 when stdin cannot be read, when stdin is not valid JSON, when its API key cannot be sent as a header value, when it cannot connect to the daemon (daemon not running, or a configured bind address that does not form a valid URL), when the connection yields no valid HTTP response, when the daemon does not answer within the time limit, or when the daemon answers with any status outside 2xx. It exits 0 otherwise.

All five client subcommands send through one function, `send_to_daemon`, so they treat a missing answer alike, and every status outside 2xx is a failure for all of them. A rejected request prints `Error: {subcommand} failed with status {status}`, for example `Error: state-active failed with status 404 Not Found`. The four hook subcommands print nothing else about the response: the status alone tells a wrong key from an unknown session. On 2xx the four hook subcommands print nothing about the response, and their stdout stays empty because Claude Code can add a hook's stdout to the conversation. Debug logging is the exception: when `RUST_LOG` enables it, every subcommand writes its log lines to stdout. `navigate` prints `Navigated to session {id}`.

`navigate` adds the daemon's reason to a rejection when the response carries one, as a JSON body with a non-empty `error` string: `Error: navigate failed with status {status}: {reason}`, for example `Error: navigate failed with status 500 Internal Server Error: tmux ["switch-client", "-t", "%42"] failed`. A person runs `navigate` and is waiting for a pane to appear, and the status alone does not say which step failed. Without a readable reason, because the body is empty, has another shape, or does not arrive within the time limit, the message ends at the status.

No status is exempt. A `401` means the client's key is not the one the running daemon holds, usually because the key was rotated without restarting the daemon, and every hook fails until it is restarted. A `404` from `notify` or `state-active` means the daemon is not tracking the session, so the notification or state change was lost. That can happen in ordinary use, when the daemon has already reaped a session that is still sending hooks.

A request that runs out of time prints `Error: {subcommand} timed out after 5 seconds waiting for the botsignal daemon`. The wording differs from the connection error because the remedy does: a daemon that cannot be reached needs starting, and one that does not answer needs restarting, by SIGKILL if a stuck request holds up its graceful shutdown (`daemon` § Shutdown). A timeout does not say whether the daemon acted on the request, which may still take effect after the client has given up. The client never retries, since a second `notify` could notify the user twice.

An API key that cannot be sent as a header value (one containing a newline, say) is checked before the client attempts a connection. It is reported on its own, as `Error: the botsignal API key contains characters that can't be sent in a header`, naming neither the key nor an address the client never dialed; checking it separately from a failed connection keeps that message from pointing at `BOTSIGNAL_BIND` or the daemon's address when the fault is `BOTSIGNAL_API_KEY` or `api_key` in the config.

A failed connection prints `Error: could not connect to botsignal daemon at {bind}:{port}: {cause}`, for example `Error: could not connect to botsignal daemon at 127.0.0.1:3456: Connection refused (os error 61)`. A bind address that does not form a valid URL is reported the same way. The address is printed as configured, because the cause of a malformed one (`invalid port number`) does not repeat the value that is wrong.

A connection that closes early, or that answers with something other than HTTP, prints `Error: {subcommand} connected to the botsignal daemon at {bind}:{port} but got no valid response: {cause}`, for example with the cause `connection closed before message completed`. The daemon may have been killed mid-request, or another program may be listening on its port. Like a timeout, this does not say whether the daemon acted on the request.

In both messages, `{cause}` is the innermost error the HTTP library reports, in that library's or the operating system's own words. The errors wrapped around it mostly name the library's internal steps, so they stay out of the message. For the cases where they matter, the whole chain, outermost error first, is logged at debug level: running the command with `RUST_LOG=botsignal=debug` shows it on stdout with the other log lines, and stderr is the same as without it. Neither the messages nor that log line contains the API key. The API key check runs before either message and never reaches the HTTP library, so it produces no error chain to log; its one-line message is the only diagnostic.

`debug get-claude-processes` lists processes once and hands that listing to discovery, so the processes it counts are the ones it can describe. When discovery reports the listing as failed, the command prints `Error: could not read the process table` and exits 1. Saying that no Claude processes were found would send the user looking for a matching problem that isn't there.

The exit code for a rejected or unanswered request is 1 and never 2. Claude Code reports a hook that exits 1 and carries on, but treats exit 2 as an instruction to block: on `UserPromptSubmit` it would discard the user's prompt. A monitoring failure must not stop the session being monitored.

## Segment boundaries

- **daemon** (`DAEMON-*`) owns everything `start` does once invoked: discovery seeding, background task spawn, permission checks, bind, graceful shutdown. This segment owns only that `start` exists and is the daemon's entry point.
- **auth** (`AUTH-*`) owns key generation, format, storage, and the server-side Bearer middleware. This segment owns which key the client sends and where it looks for it; `keygen`'s subcommand surface is specified here, its key semantics there.
- **settings** (`CFG-*`) owns `settings.toml`'s schema, the config path, and the precedence rules inside `get_port`/`get_bind_address`/`get_terminal_app`. This segment specifies that the client resolves its target through them.
- **notifications** (`NOTIF-*`) owns the `/notify` server contract — dedup, sound resolution, suppression, subtitle composition. This segment owns only the request the client constructs.
- **session-registry** (`REG-*`) owns what `/session-add` and `/session-remove` do with a request, including how the `"tmux"` sentinel is later filtered.
- **session-state** (`SESS-*`) owns the state each request produces; `state-active` is one of its named triggers.
- **platform** (`PLAT-*`) owns pane focus and terminal activation; the `/navigate` route's contract belongs to session-registry. This segment owns the `navigate --session-id` client only.
- **discovery** (`DISC-*`) owns `detect_terminal_app`, `find_claude_ancestor`, and `enumerate_claude_processes`; this segment calls the first two from `session-add` and, from `debug get-claude-processes`, the last one's judgment of a listing (`claude_processes_in`).

## Relies on

- Client subcommands read the settings file, and create it when it is missing, at the path settings resolves (`settings` § Config file location, CFG-004). Pinned by `a_hook_run_before_the_daemon_creates_the_settings_file_the_daemon_reads` in `tests/cli_tests.rs`.
- `session-add` sends the pid that discovery identifies as the session's process (`discovery` § Process identity, DISC-026, DISC-027). Pinned by `a_hook_registered_session_lives_exactly_as_long_as_its_claude_process` in `tests/claude_ancestor_tests.rs`.
- `debug get-claude-processes` prints the processes discovery enumerates, and tells a failed listing from an empty one (`discovery` § Process identity, § When the process table cannot be read, DISC-001 to DISC-003, DISC-030, DISC-031). Pinned by `debug_command_reports_a_failed_listing` in `tests/failed_listing_tests.rs`.
- The pid travels in the registration request's field for it (`session-registry` § Registration: `POST /session-add`, REG-032). Pinned by `sends_the_pid_of_the_claude_process_above_an_intermediate_shell` in the same file.
- The hook's `source` travels in the registration request's field for it (`session-registry` § Registration: `POST /session-add`, REG-037, REG-048). Pinned by `a_resumed_session_replaces_the_one_its_process_ran_before` in the same file.
- Every client subcommand sends the header the daemon's middleware requires, and reports the middleware's rejection when its key is wrong (`auth` § Bearer middleware, AUTH-012, AUTH-013, AUTH-016). Pinned by `accepted_hook_requests_exit_zero_and_print_nothing` and `every_hook_subcommand_reports_a_rejected_key` in `tests/cli_tests.rs`.
- `notify` reports the daemon's answer for a session it does not track (`notifications` § The `/notify` contract, NOTIF-003). Pinned by `notify_and_state_active_report_an_untracked_session` in `tests/cli_tests.rs`.
- `state-active` does the same (`session-state` § State transition sources, SESS-008). Pinned by the same test.
- `session-remove` stays silent for a session the daemon does not track (`session-registry` § Deregistration: `POST /session-remove`, REG-014). Pinned by `session_remove_of_an_untracked_session_exits_zero_and_prints_nothing` in `tests/cli_tests.rs`.
- `navigate` reports success only when the daemon says the pane was focused, and otherwise shows the reason the daemon gives (`session-registry` § Navigation: `POST /navigate`, REG-029, REG-050, REG-051). Pinned by `navigate_shows_why_the_daemon_could_not_navigate` in `tests/cli_tests.rs`, which runs `navigate` against a daemon on `NoopPlatform`.
- The remedy for a timeout, here and in the README, follows from how the daemon drains requests when it is stopped (`daemon` § Shutdown, DAEMON-013, DAEMON-014). Unpinned: it shapes advice, not behavior.
- Client subcommands find the daemon, and `session-add` names the terminal, through the settings resolvers (`settings` § Precedence resolvers, CFG-012 to CFG-016, CFG-022 to CFG-024). The port from the environment is pinned by `custom_port_via_env_var` in `tests/cli_tests.rs`; the rest is unpinned.

## Decisions & Alternatives

| Decision | Chosen | Alternatives Considered | Rationale |
|----------|--------|------------------------|-----------|
| Hook adapter shape | One binary with per-event subcommands, hook JSON on stdin | Hooks `curl` the API; a wrapper shell script per event | Stdin parsing, pane capture, and key handling stay in one place; hook config is one line per event and survives payload-format changes. |
| Pane as CLI argument, not payload field | Positional optional arg, `$TMUX_PANE` expanded by the shell | Read `TMUX_PANE` from the CLI's own environment | [inferred] The hook command runs in the session's pane, so the shell already has the value; an explicit argument makes the association visible in hook config and testable without a live tmux. |
| Source of the session's pid | `session-add` climbs its own process ancestors | A `$PPID` argument in hook config; the daemon infers it from the connection | Hook configs keep working unchanged, and the immediate parent may be a shell or a nested Claude child rather than the session's process. |
| One `notify` subcommand for three hook events | Branch on `hook_event_name` inside `build_notify_request` | `notify`, `notify-stop`, `notify-question` subcommands | All three produce the same daemon call; branching in code keeps hook config uniform and lets a new hook event be absorbed without users re-editing `settings.json`. |
| Ignored `PreToolUse` events | Return `None` and exit 0 silently | Exit non-zero; send nothing but log | A `PreToolUse` hook without a matcher fires on every tool call; a loud failure per tool call would be worse than silence. Exit 0 keeps Claude Code from reporting a hook error. |
| Which response statuses are errors | Every status outside 2xx, `404` included | Report only `401`; exempt `404` from `notify` and `state-active` | A `404` means the daemon dropped the event, and staying silent hides an untracked session. The cost is a visible hook error for a session the daemon has reaped. |
| The daemon's reason in a rejection | Printed by `navigate` only | Printed by every client subcommand; by none | A failed navigation has causes the status cannot tell apart. The hook subcommands' rejections are told apart by status, and their stderr appears inside Claude Code, where one short line is enough. |
| Time limit on a request | 5 seconds, fixed, for all five subcommands | No limit; 1–2 seconds; a setting; a limit per subcommand | The daemon normally answers in milliseconds, but `/notify` and `/navigate` run subprocesses and read transcripts before answering, so a 1–2 second limit could report a busy daemon as hung. 5 seconds is still a tolerable worst case for a prompt held up by `UserPromptSubmit`. Nothing yet needs it to be adjustable. |
| Proxy settings | Ignored | Honor them and rely on the user's `NO_PROXY` | The daemon is always on the same machine, so a proxy can only expose the key or break the request. Relying on `NO_PROXY` leaves both to each user's environment. |
| Failures after connecting | Their own message, saying the client connected but got no valid response | Report every transport failure as `could not connect` | "Could not connect" sends the user to start a daemon that is already running, or was until it died mid-request, and hides that the request may have taken effect. |
| Detail in a transport failure message | The address and the innermost error | The full error chain; the innermost error without the address | The full chain is long, mostly names the HTTP library's internal steps, and for a malformed bind address never shows the address. |
| An API key that can't be sent as a header | Checked before connecting, its own message | Let it reach the HTTP library and report it like any other failed connection | The library's builder-error text ("failed to parse header value") says nothing about the key, so the resulting message named an address that was never wrong, sending a reader toward `BOTSIGNAL_BIND` instead of `BOTSIGNAL_API_KEY`. |
| Where the full error chain appears | A debug log line, enabled through `RUST_LOG` | A `--verbose` flag; nowhere | Every subcommand already honors `RUST_LOG`, and an environment variable can be set for one run or for all hooks without editing each hook command. A flag would be a second switch for the same purpose, and would need a meaning for every subcommand, `start` included. |
| Exit code for a rejected or unanswered request | 1 | 2; a distinct code per status | Claude Code treats exit 2 from a hook as a request to block the prompt or tool call. Hooks cannot act on finer codes, and the status is already on stderr. |
| Truncation limits 80 / 200 | Title 80, body 200, char-aware with `...` | No truncation; single shared limit | [inferred] Notification titles are elided by the OS well before 200 chars, so a separate, tighter title budget keeps the question readable; the body limit bounds an arbitrarily long assistant message. |
| `"tmux"` as `terminal_app` when a pane is given | Sentinel string resolved daemon-side | Detect the real terminal even inside tmux; send `None` | [inferred] Inside tmux the client cannot know which terminal emulator is drawing the pane, and the daemon already holds a configured default; the sentinel defers the decision to where the answer exists. |
| Key resolution generates on demand | `BOTSIGNAL_API_KEY` else `ensure_api_key` | Fail with "run `botsignal keygen`" when no key exists | [inferred] A hook that fails because the key file does not exist yet is a confusing first-run experience; generating matches what the daemon does on startup. The cost is a hook writing config (see Quirks). |
| Notify pane attached after normalization | Set `req.tmux_pane` on the built request | Pass the pane into `build_notify_request` | Keeps the normalizer a pure function of the hook payload, so payload mapping is testable without CLI arguments. |
| Fallthrough deserialization for unknown events | `serde_json::from_value::<NotifyRequest>` | Explicit arm per known `hook_event_name` | The `Notification` payload is already `NotifyRequest`-shaped; a permissive fallthrough means a new notification-shaped hook event works with no code change, and unknown `notification_type` values reach the daemon intact. |

## Open Questions & Future Decisions

1. **Should the ignored pane argument be removed from `session-remove` and `state-active`?** Removing it would break every existing hook config that passes `$TMUX_PANE` uniformly; keeping it is free but misleading.
2. **Should `navigate` grow the inverse of the hook subcommands** — a `status` or `list` subcommand — so operators can use the CLI without curl? Nothing today reads from the daemon via the CLI.

## Technical Debt & Inconsistencies

- The four hook subcommands each carry their own copy of the stdin handling (read to EOF, parse, report the error), so a change to how payload errors are reported must be made in each.
- `session-remove` and `state-active` declare a `tmux_pane` positional argument and bind it to `_`. It is parsed and discarded.
- `build_notify_request` folds two unrelated outcomes into `None`: "this `PreToolUse` was intentionally ignored" and "this payload failed to deserialize". The caller treats both as silent success, so a malformed non-hook payload produces a stderr line and exit 0.
- The `Stop` and `PreToolUse` arms index `raw["session_id"]`, which panics if `raw` is not a JSON object, while every other field access uses the safe `.get()` form.
- `truncate_message` computes `max - 3`; a caller passing `max < 3` with a longer string panics in debug builds and silently returns the whole string plus `...` in release. Nothing enforces a floor.
- `tracing_subscriber` is initialized for every subcommand, but the one-shot clients report through `eprintln!`; the only log lines they produce are debug-level ones: the error chain of a transport failure, and otherwise mostly the HTTP library's own.
- `navigate` hand-rolls its body as `serde_json::json!({"session_id": …})` instead of using a request struct, so the client and the route's `NavigateRequest` can drift without a compile error.
- CLI coverage in `tests/cli_tests.rs` spawns the real binary, but the notify-forwarding tests bind the daemon's state and never inspect it, so the `tmux_pane` plumbing they are named for is not actually asserted. Malformed stdin is untested for every subcommand, and `build_notify_request`'s `Stop`, ignored-`PreToolUse`, and fallthrough arms are untested (`tests/question_preview_tests.rs` covers only the AskUserQuestion title).

## Behavioral Quirks

- **A hook can create your config.** Any hook subcommand run before the daemon has ever started calls `ensure_api_key`, which creates `~/.config/botsignal/settings.toml` with a freshly generated key. The daemon started later adopts that key, so it works — but the file's author is a hook, not `keygen` or `start`.
- **An empty `BOTSIGNAL_API_KEY` is not a key.** The env var is honored only when non-empty; setting it to `""` falls through to the config file rather than sending an empty bearer token. `BOTSIGNAL_BIND` behaves the same way.
- **A session the daemon does not know makes hooks fail visibly.** `notify` and `state-active` exit 1 on the `404` for every event until the session is tracked again. `session-remove` does not, because `/session-remove` answers `200` for an unknown session (`REG-014`).
- **`session-remove` rarely gets to report a timeout.** Claude Code gives `SessionEnd` hooks 1.5 seconds by default and cancels the hook when they run out, before the client's 5-second limit. The timeout error appears only when the hook is configured with a longer `timeout` or the command is run directly.
- **`notify` exits 0 when it sends nothing.** A non-`AskUserQuestion` `PreToolUse` — the common case if the hook's `matcher` is missing — returns before any HTTP call. This is indistinguishable from a successful notification by exit code alone.
- **`terminal_app` is `"tmux"`, which is not a terminal app.** `session-add` sends the literal string as a sentinel; the daemon filters it out when it needs a real application name.
- **The pane argument is meaningful for exactly two subcommands.** Hook configs pass `$TMUX_PANE` to all four hook subcommands for uniformity, but only `session-add` and `notify` do anything with it.

## References

- `cli-specs.md` — this segment's EARS specs (`CLI-*`).
- `docs/intent/daemon/` — what `start` does after launch (`DAEMON-*`).
- `docs/intent/notifications/` — the `/notify` server contract this segment's `notify` feeds (`NOTIF-*`).
- `docs/high-level-design.md` — tenets; the hook fast path this segment implements the client half of.
- `src/main.rs` (clap surface, client subcommands, `load_client_config`, `send_to_daemon`, `post_to_daemon`, `navigate`), `src/lib.rs` (`build_notify_request`, `truncate_message`, `get_port`).
- `tests/cli_tests.rs`, `tests/question_preview_tests.rs`, `tests/claude_ancestor_tests.rs`.
