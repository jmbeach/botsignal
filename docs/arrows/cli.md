# Arrow: cli

The `botsignal` subcommand surface — hook stdin parsing, notify-payload normalization, and the HTTP client that reaches the daemon.

## Status

**MAPPED** - 2026-08-02. The LLD and 30 EARS specs were drafted from a line-by-line reading of the clap surface and the five client subcommands. One open gap (CLI-028) covers the segment's largest behavioural hole: four of the five clients discard the daemon's response entirely. Spec-to-test verification has not been run.

## References

### HLD
- `docs/high-level-design.md` — the `cli` (CLI) row of the segment table; the "hooks call a thin CLI" design decision.

### LLD
- `docs/intent/cli/cli-design.md`

### EARS
- `docs/intent/cli/cli-specs.md` (28 specs)

### Tests
- `tests/cli_tests.rs` — spawns the real binary; eleven tests, four of which assert only the exit code
- `tests/question_preview_tests.rs` — `build_notify_request`'s `AskUserQuestion` title path
- `tests/claude_ancestor_tests.rs` — the `pid` `session-add` sends, run under real process trees (`CLI-029` / `CLI-030`)

### Code
- `src/main.rs` (clap surface, client subcommands, `load_client_config`)
- `src/lib.rs` (`build_notify_request`, `truncate_message`, `get_port`)

## Architecture

**Purpose:** Give Claude Code hooks one short command per event. The CLI centralizes stdin parsing, pane-ID capture, and API-key handling so payload-format changes live in one binary instead of in every user's hook config.

**Key Components:**
1. Subcommand surface — `start`, `session-add`, `session-remove`, `notify`, `state-active`, `navigate`, `keygen`, `debug get-claude-processes`.
2. Hook payload intake — read stdin to EOF, deserialize as Claude Code hook JSON, take an optional positional tmux pane argument.
3. `build_notify_request` — normalizes `Stop` and `PreToolUse`/`AskUserQuestion` events into the daemon's notify shape, with `truncate_message` doing character-counted truncation.
4. `load_client_config` — resolves bind, port, and API key for every client subcommand.

## EARS Coverage

| Category | Spec IDs | Implemented | Deferred | Gaps |
|----------|----------|-------------|----------|------|
| Subcommand surface | CLI-001 to CLI-005 | 5 | 0 | 0 |
| Hook payload intake | CLI-006 to CLI-009 | 4 | 0 | 0 |
| Request construction | CLI-010 to CLI-014 | 5 | 0 | 0 |
| Notify payload normalization | CLI-015 to CLI-020 | 6 | 0 | 0 |
| navigate | CLI-021 to CLI-022 | 2 | 0 | 0 |
| Client configuration and transport | CLI-023 to CLI-028 | 5 | 0 | 1 |
| Session process identity | CLI-029 to CLI-030 | 2 | 0 | 0 |

**Summary:** 29 of 30 specs implemented; 1 open gap; none deferred.

## Key Findings

1. **Exit 0 does not mean the daemon accepted it** — four of the five client subcommands discard the HTTP response entirely, so authentication failures and unknown-session responses are invisible. Exit code 1 signals only transport failure. A `session-add` against a daemon with a rotated key exits 0 and registers nothing (`CLI-028`).
2. **Five near-verbatim copies of the same client body** — roughly 30 lines each (read stdin, parse, build URL, POST, match). Any change to error handling, headers, or timeouts must be made five times, which is why `navigate`'s status check exists in only one of them.
3. **Two panic paths in payload handling** — the `Stop` and `PreToolUse` arms index `raw["session_id"]`, which panics if `raw` is not a JSON object, while every other field access uses the safe `.get()` form; and `truncate_message` computes `max - 3`, so a caller passing `max < 3` with a longer string panics in debug builds and silently returns the whole string plus `...` in release.
4. **`build_notify_request` folds two unrelated outcomes into `None`** — "this `PreToolUse` was intentionally ignored" and "this payload failed to deserialize" are indistinguishable to the caller, so a malformed payload produces a stderr line and exit 0.
5. **`session-remove` and `state-active` parse a `tmux_pane` positional argument and bind it to `_`** — accepted and discarded (`CLI-009`).
6. **`debug get-claude-processes` samples the process table twice** — it builds its own `System` and also calls `enumerate_claude_processes`, which builds another one internally, so a process that exits between samples is counted but not printed.
7. **Coverage is thin where it looks thickest** — the notify-forwarding tests in `tests/cli_tests.rs` bind the daemon's state and never inspect it, so the `tmux_pane` plumbing they are named for is not asserted. Malformed stdin is untested for every subcommand, and `build_notify_request`'s `Stop`, ignored-`PreToolUse`, and fallthrough arms are untested.

## Work Required

### Must Fix
1. CLI-028 — report a non-success daemon response to stderr and exit non-zero from `session-add`, `session-remove`, `state-active`, and `notify`. Today a rotated key silently breaks every hook.

### Should Fix
2. Factor the five client bodies into one helper so error handling, headers, and timeouts have a single definition.
3. Replace the two `raw["session_id"]` index panics with the safe `.get()` form used elsewhere, and give `truncate_message` a floor on `max`.
4. Split `build_notify_request`'s `None` into "intentionally ignored" and "parse failed" so the caller can distinguish them.
5. Test malformed stdin for each subcommand and the untested `build_notify_request` arms.

### Nice to Have
6. Drop the discarded positional pane argument from `session-remove` and `state-active`, or make it meaningful.
7. Give `navigate` a request struct instead of a hand-rolled `serde_json::json!` body, so it cannot drift from the route's `NavigateRequest`.
8. Skip `tracing_subscriber` initialization for the one-shot client subcommands, which report exclusively through `eprintln!`.
