# Arrow: cli

The `botsignal` subcommand surface — hook stdin parsing, notify-payload normalization, and the HTTP client that reaches the daemon.

## Status

**MAPPED** - 2026-12-23. The LLD and 39 EARS specs cover the clap surface and the five client subcommands, with no open gaps. Spec-to-test verification has not been run.

## References

### HLD
- `docs/high-level-design.md` — the `cli` (CLI) row of the segment table; the "hooks call a thin CLI" design decision.

### LLD
- `docs/intent/cli/cli-design.md`

### EARS
- `docs/intent/cli/cli-specs.md` (39 specs)

### Tests
- `tests/cli_tests.rs` — spawns the real binary against a test daemon: request effects, the forwarded `source`, response status reporting, transport failure, the time limit, and ignoring proxies
- `tests/config_path_tests.rs` — `keygen` persisting and printing a key (`CLI-004`)
- `tests/question_preview_tests.rs` — `build_notify_request`'s `AskUserQuestion` title path
- `tests/claude_ancestor_tests.rs` — the `pid` `session-add` sends, run under real process trees (`CLI-029` / `CLI-030`)
- `tests/failed_listing_tests.rs` — `debug get-claude-processes` after a real failed listing, macOS only (`CLI-038`)

### Code
- `src/main.rs` (clap surface, client subcommands, `load_client_config`, `send_to_daemon`, `post_to_daemon`, `navigate`)
- `src/lib.rs` (`build_notify_request`, `truncate_message`, `get_port`)

## Architecture

**Purpose:** Give Claude Code hooks one short command per event. The CLI centralizes stdin parsing, pane-ID capture, and API-key handling so payload-format changes live in one binary instead of in every user's hook config.

**Key Components:**
1. Subcommand surface — `start`, `session-add`, `session-remove`, `notify`, `state-active`, `navigate`, `keygen`, `debug get-claude-processes`.
2. Hook payload intake — read stdin to EOF, deserialize as Claude Code hook JSON, take an optional positional tmux pane argument.
3. `build_notify_request` — normalizes `Stop` and `PreToolUse`/`AskUserQuestion` events into the daemon's notify shape, with `truncate_message` doing character-counted truncation.
4. `load_client_config` — resolves the bind address and API key for every client subcommand.
5. `send_to_daemon` — checks the API key can be sent as a header before attempting a connection, then sends every client subcommand's request straight to the daemon, ignoring proxies, and reports an unusable key, a failed connection, a connection with no valid response, or no answer within the time limit. Its callers report a non-2xx status: `post_to_daemon` for the hook subcommands, and `navigate`, which adds the daemon's reason. The two transport failures name the address and the innermost error, and log the whole error chain at debug level.

## EARS Coverage

| Category | Spec IDs | Implemented | Deferred | Gaps |
|----------|----------|-------------|----------|------|
| Subcommand surface | CLI-001 to CLI-005, CLI-038 | 6 | 0 | 0 |
| Hook payload intake | CLI-006 to CLI-009 | 4 | 0 | 0 |
| Request construction | CLI-010 to CLI-014, CLI-035 | 6 | 0 | 0 |
| Notify payload normalization | CLI-015 to CLI-020 | 6 | 0 | 0 |
| navigate | CLI-021 to CLI-022, CLI-040 | 3 | 0 | 0 |
| Client configuration and transport | CLI-023 to CLI-028, CLI-031 to CLI-034, CLI-036, CLI-037, CLI-039 | 13 | 0 | 0 |
| Session process identity | CLI-029 to CLI-030 | 2 | 0 | 0 |

**Summary:** 40 of 40 specs implemented; no open gaps; none deferred.

## Key Findings

1. **Stdin handling is copied four times** — each hook subcommand reads to EOF, parses, and reports payload errors in its own body, so a change to payload error reporting must be made in each.
2. **Two panic paths in payload handling** — the `Stop` and `PreToolUse` arms index `raw["session_id"]`, which panics if `raw` is not a JSON object, while every other field access uses the safe `.get()` form; and `truncate_message` computes `max - 3`, so a caller passing `max < 3` with a longer string panics in debug builds and silently returns the whole string plus `...` in release.
3. **`build_notify_request` folds two unrelated outcomes into `None`** — "this `PreToolUse` was intentionally ignored" and "this payload failed to deserialize" are indistinguishable to the caller, so a malformed payload produces a stderr line and exit 0.
4. **`session-remove` and `state-active` parse a `tmux_pane` positional argument and bind it to `_`** — accepted and discarded (`CLI-009`).
5. **Coverage is thin where it looks thickest** — the notify-forwarding tests in `tests/cli_tests.rs` bind the daemon's state and never inspect it, so the `tmux_pane` plumbing they are named for is not asserted. Malformed stdin is untested for every subcommand, and `build_notify_request`'s `Stop`, ignored-`PreToolUse`, and fallthrough arms are untested.

## Work Required

### Must Fix
None.

### Should Fix
1. Factor the four copies of the stdin handling into one helper.
2. Replace the two `raw["session_id"]` index panics with the safe `.get()` form used elsewhere, and give `truncate_message` a floor on `max`.
3. Split `build_notify_request`'s `None` into "intentionally ignored" and "parse failed" so the caller can distinguish them.
4. Test malformed stdin for each subcommand and the untested `build_notify_request` arms.

### Nice to Have
5. Drop the discarded positional pane argument from `session-remove` and `state-active`, or make it meaningful.
6. Give `navigate` a request struct instead of a hand-rolled `serde_json::json!` body, so it cannot drift from the route's `NavigateRequest`.
