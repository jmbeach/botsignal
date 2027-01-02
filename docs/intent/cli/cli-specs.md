---
parent: high-level-design
prefix: CLI
---

# CLI — EARS Specs

## Subcommand surface

- [x] **CLI-001**: The `botsignal` binary shall provide the subcommands `start`, `session-add`, `session-remove`, `notify`, `state-active`, `navigate`, `keygen`, and `debug get-claude-processes`.
- [x] **CLI-002**: If the user invokes `botsignal` with an unrecognized subcommand, then the binary shall print usage help to stderr and exit with a non-zero code.
- [x] **CLI-003**: When the user runs `botsignal start`, the binary shall run the daemon in the foreground of that process rather than acting as an HTTP client.
- [x] **CLI-004**: When the user runs `botsignal keygen`, the CLI shall generate a replacement API key, persist it to the config file, and print it to stdout.
- [x] **CLI-005**: When the user runs `botsignal debug get-claude-processes` and every process listing it makes succeeds (as DISC-030 judges a listing), the CLI shall print the Claude processes visible to process discovery — with pid, parent, name, exe, cmd, and cwd — to stdout and exit 0.
- [x] **CLI-038**: If any process listing made by `botsignal debug get-claude-processes` fails (as DISC-030 judges a listing), then the CLI shall print `Error: could not read the process table` to stderr, print nothing to stdout other than log output, and exit 1.

## Hook payload intake

- [x] **CLI-006**: When any of `session-add`, `session-remove`, `state-active`, or `notify` runs, the CLI shall read stdin to EOF and treat its contents as the Claude Code hook JSON payload.
- [x] **CLI-007**: If a hook subcommand (`session-add`, `session-remove`, `state-active`, `notify`) cannot read stdin, then the CLI shall print the read error to stderr and exit 1.
- [x] **CLI-008**: If the stdin contents of `session-add`, `session-remove`, or `state-active` do not deserialize as hook JSON, then the CLI shall print `Error: invalid hook JSON` with the parse error to stderr and exit 1.
- [x] **CLI-009**: The `session-remove` and `state-active` subcommands shall accept an optional positional tmux pane argument and ignore its value.

## Request construction

- [x] **CLI-010**: When `session-add` runs, the CLI shall POST to `/session-add` a body carrying the payload's `session_id`, `transcript_path`, `cwd`, and `permission_mode`, plus the tmux pane from its positional argument and a resolved `terminal_app`.
- [x] **CLI-011**: When `session-add` runs with a tmux pane argument, the CLI shall set `terminal_app` to the literal `"tmux"`; when it runs without one, the CLI shall set `terminal_app` to the terminal resolved from environment auto-detection and the config file.
- [x] **CLI-029**: When `session-add` runs beneath a Claude process, the CLI shall include in its `/session-add` request the pid identified by DISC-026.
- [x] **CLI-030**: If `session-add` finds no Claude process above it (DISC-027), then the CLI shall send its `/session-add` request with a null `pid` and shall report no error for the missing pid.
- [x] **CLI-035**: When `session-add` runs, the CLI shall include the payload's `source` unchanged in its `/session-add` request, and a null `source` when the payload has none.
- [x] **CLI-012**: When `session-remove` runs, the CLI shall POST the payload's `session_id` to `/session-remove`.
- [x] **CLI-013**: When `state-active` runs, the CLI shall POST `{ session_id, state: "active" }` to `/state-update`.
- [x] **CLI-014**: When `notify` runs, the CLI shall normalize the stdin payload into a notify request, set its `tmux_pane` field from the positional argument (absent when no argument was given), and POST it to `/notify`.

## Notify payload normalization

- [x] **CLI-015**: When the `notify` payload has `hook_event_name` `"Stop"`, the CLI shall send title `"Claude finished"`, message `last_assistant_message` truncated to 200 characters (or `"Task completed"` when that field is absent), and `notification_type` `"stop"`.
- [x] **CLI-016**: When the `notify` payload has `hook_event_name` `"PreToolUse"` with `tool_name` `"AskUserQuestion"`, the CLI shall send title `"Q: "` followed by `tool_input.question` truncated to 80 characters, message the question truncated to 200 characters, and no `notification_type`.
- [x] **CLI-017**: When the `notify` payload is a `PreToolUse` `AskUserQuestion` event whose `tool_input.question` is absent, the CLI shall send title and message `"Claude has a question"`.
- [x] **CLI-018**: When the `notify` payload has `hook_event_name` `"PreToolUse"` and `tool_name` other than `"AskUserQuestion"`, the CLI shall send no HTTP request and exit 0.
- [x] **CLI-019**: When the `notify` payload has any `hook_event_name` other than `"Stop"` or `"PreToolUse"`, the CLI shall deserialize the payload directly as the notify request, forwarding its `title`, `message`, and `notification_type` unchanged; if that deserialization fails, then the CLI shall print `Error: invalid hook JSON` to stderr, send no request, and exit 0.
- [x] **CLI-020**: When notify-payload normalization truncates a string, the CLI shall count characters rather than bytes and shall replace the truncated tail with `...` so the result does not exceed the limit.

## navigate

- [x] **CLI-021**: When the user runs `botsignal navigate --session-id <id>`, the CLI shall POST `{"session_id": "<id>"}` to `/navigate` and, on a 2xx response, print a success message naming the session to stderr.
- [x] **CLI-022**: If `/navigate` responds with a non-2xx status and no reason that the CLI can print (CLI-040), then the CLI shall print `Error: navigate failed with status {status}` to stderr, where `{status}` is the status code and its standard reason phrase, print nothing else about the response, and exit 1.
- [x] **CLI-040**: If `/navigate` responds with a non-2xx status and its body, received in full within 5 seconds of the CLI starting its connection attempt, is a JSON object whose `error` field is a non-empty string, then the CLI shall print `Error: navigate failed with status {status}: {reason}` to stderr, where `{status}` is the status code and its standard reason phrase and `{reason}` is that string, print nothing else about the response, and exit 1.

## Client configuration and transport

- [x] **CLI-023**: When any client subcommand (`session-add`, `session-remove`, `state-active`, `notify`, `navigate`) issues its request, the CLI shall include an `Authorization: Bearer <api_key>` header.
- [x] **CLI-024**: When any client subcommand builds its request URL, the CLI shall address `http://<bind>:<port>`, taking the port from `BOTSIGNAL_PORT` when set, otherwise the `port` config value, otherwise 3456.
- [x] **CLI-025**: When any client subcommand builds its request URL, the CLI shall take the bind address from `BOTSIGNAL_BIND` when set and non-empty, otherwise the `bind` config value, otherwise `127.0.0.1`.
- [x] **CLI-026**: When any client subcommand resolves its API key, the CLI shall use `BOTSIGNAL_API_KEY` when set and non-empty, and otherwise read the key from the config file, generating and persisting one when the file has none.
- [x] **CLI-027**: If a client subcommand cannot connect to the daemon's address for a reason other than running out of time (CLI-032), for example because nothing is listening there or because the configured bind address does not form a valid URL, then the CLI shall print `Error: could not connect to botsignal daemon at {bind}:{port}: {cause}` to stderr, where `{bind}` and `{port}` are the bind address and port the request was addressed to (CLI-024, CLI-025), exactly as resolved, and `{cause}` is the text of the innermost error in the failure's error chain (for example `Connection refused (os error 61)`), print nothing else about the failure to stderr, and exit 1.
- [x] **CLI-032**: If the daemon's response status has not arrived within 5 seconds of any client subcommand (`session-add`, `session-remove`, `state-active`, `notify`, `navigate`) starting its connection attempt, then the CLI shall abandon the request without retrying it, print `Error: {subcommand} timed out after 5 seconds waiting for the botsignal daemon` to stderr, where `{subcommand}` is the subcommand's name, print nothing else about the failure, and exit 1.
- [x] **CLI-034**: If a client subcommand connects to the daemon's address but the request then fails without a valid HTTP response, for a reason other than running out of time (CLI-032), then the CLI shall not retry the request, shall print `Error: {subcommand} connected to the botsignal daemon at {bind}:{port} but got no valid response: {cause}` to stderr, where `{subcommand}` is the subcommand's name, `{bind}` and `{port}` are the bind address and port the request was addressed to (CLI-024, CLI-025), exactly as resolved, and `{cause}` is the text of the innermost error in the failure's error chain, print nothing else about the failure to stderr, and exit 1.
- [x] **CLI-036**: When a client subcommand (`session-add`, `session-remove`, `state-active`, `notify`, `navigate`) reports a failure under CLI-027 or CLI-034, the CLI shall log one debug-level event to stdout, under the log target `botsignal`, that carries the text of every error in the failure's error chain, outermost first; it appears only when `RUST_LOG` enables that level for that target.
- [x] **CLI-037**: The CLI shall not include the API key in the message or the log line it produces for a failure under CLI-027, CLI-034, or CLI-039.
- [x] **CLI-039**: If a client subcommand's API key cannot be sent as a header value (for example, one containing a newline), then the CLI shall, without attempting to connect to the daemon, print `Error: the botsignal API key contains characters that can't be sent in a header` to stderr, print nothing else about the failure to stderr, and exit 1.
- [x] **CLI-033**: When any client subcommand (`session-add`, `session-remove`, `state-active`, `notify`, `navigate`) sends its request, the CLI shall connect directly to the daemon's address, ignoring proxy settings from environment variables (such as `HTTP_PROXY` and `ALL_PROXY`) and from the operating system.
- [x] **CLI-028**: If the daemon responds to a request from `session-add`, `session-remove`, `state-active`, or `notify` with any non-2xx status, `404` included, then the CLI shall print `Error: {subcommand} failed with status {status}` to stderr, where `{subcommand}` is the subcommand's name and `{status}` is the status code and its standard reason phrase (for example `Error: state-active failed with status 404 Not Found`), print nothing else about the response, and exit 1.
- [x] **CLI-031**: When the daemon responds to a request from `session-add`, `session-remove`, `state-active`, or `notify` with a 2xx status, the CLI shall print nothing to stdout other than log output enabled through `RUST_LOG`, print nothing about the response to stderr, and exit 0.
