---
parent: high-level-design
prefix: DISC
---

# Discovery

## Context and Current State

This segment answers "which Claude Code sessions are running on this machine right now, and which transcript belongs to each?" without any help from hooks. It is the recovery mechanism of the HLD's three layers: sessions started before the daemon, sessions whose hooks were never wired, and sessions surviving a daemon restart all enter the session map through here. Nothing about a session is persisted between daemon runs — the machine itself (process table, `~/.claude/projects`, tmux) is the record, and discovery re-derives sessions from it.

The pipeline has five stages, all in `src/process_discovery.rs`, with the pane lookup coming from `src/tmux.rs`:

1. **Enumerate processes** — every running Claude CLI process, with pid, parent pid, cwd, and start time.
2. **Enumerate session files** — every `*.jsonl` transcript under `~/.claude/projects/<project-dir>/`, each tagged with the project directory it represents.
3. **Match** — for each process, the set of transcripts whose project path plausibly contains the process's cwd, narrowed by transcript age.
4. **Deduplicate** — assign at most one transcript to each process when several processes share a project directory.
5. **Enrich** — turn each surviving (process, transcript) pair into a `Session`: tmux pane and its session/window names, git branch, permission mode, state, `last_updated`, terminal app.

`discover_sessions()` is the entry point; `discover_sessions_with_processes(processes, pane_pid_map)` is the same pipeline with its two environment reads injected, which is what tests drive. The pipeline short-circuits to an empty result when the process table cannot be read, when no Claude process is running, when `HOME` is unset, or when `~/.claude/projects` does not exist.

Discovery is deliberately the *only* startup detection path. Earlier tmux-based detection matched the pane's `pane_current_command` against the string `claude`; the Claude CLI reports its version string (e.g. `2.1.76`) as the pane command often enough that string matching missed live sessions entirely. OS-level process inspection is immune to that, and tmux is consulted only to decorate a session that process inspection already found.

This segment also owns terminal-emulator detection (`detect_terminal_from_env`, `detect_terminal_app`) and git-branch resolution (`resolve_git_branch`) — both used at discovery, and both consumed elsewhere (the settings segment's terminal resolver, and session registration on `/session-add`).

## Process identity

One session can appear in the process table as several Claude processes, because the runtime spawns a child of itself. The session's process is the **topmost** of an unbroken parent-child run of Claude processes. Enumeration keeps only that one. A Claude session launched from another session's shell has the shell as its parent, so it is a separate session with its own process.

`find_claude_ancestor()` answers the same question from inside a session: starting at the current process, it climbs to the nearest Claude ancestor, then keeps climbing while the parent is also Claude, and returns that pid. Both paths use the same Claude-process test and the same topmost rule, so the pid a hook reports is one that enumeration also lists. The search for the nearest Claude ancestor covers at most 20 ancestors, and returns `None` when it finds none or an ancestor cannot be read first. The cap does not apply to the climb from there, which ends at the first parent that is not Claude or cannot be read; stopping it early would report a pid that enumeration drops.

## When the process table cannot be read

`enumerate_claude_processes()` returns `None` when the process table could not be read, and a list, possibly empty, when it could. "No Claude is running" and "nobody knows what is running" call for opposite reactions from a consumer that deletes sessions, so the two never share a value. The judgment itself is `claude_processes_in(&System)`, which takes a listing already made, so that a caller with a listing of its own gets the same answer.

`sysinfo` reports no error when listing fails. On macOS it sizes a buffer with one system call and fills it with a second; if either call fails, or the table has outgrown the buffer in between, it leaves its process map empty and carries on. Linux behaves the same way when `/proc` cannot be opened. The evidence is in the map itself: a listing that worked always contains the process that asked for it, so a listing without the current process is a failed one.

Enumeration logs a failed listing only at `debug`, because what the failure means depends on the caller. Each daemon caller reports it on stderr, where `RUST_LOG` cannot hide it, and names the consequence.

Startup discovery lists up to three times, 100 ms apart, before giving up. A table that outgrew the buffer once will probably fit the next time. If every attempt fails, discovery returns no sessions and says on stderr that running sessions will not be listed. They stay unlisted until their `SessionStart` hook fires again: only `/session-add` registers a session, and the other hooks get a 404 for one the daemon does not know.

The check covers the listing as a whole. A single process whose details cannot be read is skipped as if it were not running, and a daemon that the operating system lets see only some processes gets a listing that looks complete.

## The matching chain

A Claude process knows its cwd; a transcript knows its project directory. Neither knows the other, so matching is a chain of two heuristics.

**Direct match (preferred).** `enumerate_session_files` prefers the `project_path` field of the project directory's `sessions-index.json`, which is a real absolute path written by Claude Code. A process matches a project path when the cwd equals it exactly, or when the cwd starts with it *and* the remainder starts with `/`. The separator requirement is what keeps `/my-project-extra` from matching the project `/my-project`.

**Encoded-path fallback.** When `sessions-index.json` is missing or unparseable, the project path degrades to the raw directory name, which Claude Code derives from the real path by replacing separators with dashes. The fallback recreates that encoding — `encode_path` maps both `/` and `_` to `-` — and compares it to each directory name in `~/.claude/projects`. It runs only when direct matching produced nothing at all, per process.

The encoding is lossy in both characters it touches: `/a_b` and `/a/b` encode identically, so a process in one can be matched to the other's transcripts. Nothing downstream can detect the confusion.

**Age filter.** The candidates for a process are then filtered to transcripts modified *strictly after* `process_start - 5s`. A transcript older than the process that supposedly writes it belongs to a previous session in the same directory. The 5-second grace absorbs the coarseness of the clocks involved: process start time is whole-second, transcript mtime is not, and a session's first transcript write can land marginally before the reported start second.

## Deduplication

Several Claude processes frequently share one project directory, so several processes see the same candidate list. Deduplication assigns each transcript to exactly one process:

- Processes are sorted newest-start-time first.
- Each process in that order takes its most-recently-modified candidate that no earlier process has claimed.
- A process whose candidates are all claimed (or which had none) gets no session id and is dropped from the discovery output entirely.

Newest-first is the heuristic that makes the common case right: when two sessions run in one directory, the newer process is the one that owns the newer transcript. The result is a best-effort assignment, not a proof — nothing in the process or the transcript actually names the other.

Dropping unmatched processes is deliberate. A session with no transcript would carry no state, no permission mode, and no anchor, and it would stay listed for as long as its process ran.

## Enrichment of a discovered session

| Field | Source at discovery |
|---|---|
| `session_id` | transcript filename stem (the `.jsonl` basename) |
| `transcript_path` | matched candidate's path |
| `cwd` | the process's cwd |
| `pid` | the process's pid when the assignment is unambiguous; otherwise `None` (below) |
| `tmux_pane` | pane whose shell pid equals the process's `parent_pid`, via `build_pane_pid_map()` |
| `tmux_session_name`, `tmux_window_name` | `resolve_tmux_context(pane)`, both `None` when no pane |
| `terminal_app` | `"tmux"` when a pane was found; otherwise `detect_terminal_from_env()` (may be `None`) |
| `branch` | `resolve_git_branch(cwd)` |
| `permission_mode` | the pane reading's permission mode when the session has a pane and the reading reports one; otherwise `None` |
| `current_state` | per session-state's startup rule (SESS-011): the pane reading when readable, else transcript inference, else `active` |
| `last_updated` | transcript mtime as RFC3339; `None` when the transcript cannot be stat'd |
| `last_state_change_message_uuid` | newest uuid-bearing transcript entry; `None` when there is none or the read does not complete |
| `prev_state_change_message_uuid` | `None` |
| `last_lines`, `pinned` | `None` / `false` |

An assignment is unambiguous when no other enumerated process had any of the same candidate transcripts. When processes do share candidates, recency decides which transcript goes to which process, and that guess can be backwards. Recording a guessed pid would let the reaper delete the live session and keep the dead one, so those sessions carry no pid and are tracked by directory until their `SessionStart` hook registers them.

The pane lookup keys on the *shell* pid of each pane matched against the Claude process's parent pid, which holds when Claude is launched directly from the pane's shell. A wrapper script, `env`, or a subshell between the two inserts an extra ancestor, the parent pid stops matching any pane, and the session is built with `tmux_pane: None` and no diagnostic.

`terminal_app` is a routing hint, not a fact about the terminal: the literal `"tmux"` tells the notification click path to focus a pane rather than activate an application. For non-tmux sessions discovery falls back to sniffing the *daemon's* environment, which is right only when the discovered session happens to run under the same emulator as the daemon.

## Terminal detection

Two functions, layered.

`detect_terminal_from_env()` checks terminal-specific variables in a fixed order, each winning outright over everything below it: `GHOSTTY_RESOURCES_DIR` → `Ghostty`; `ALACRITTY_LOG` or `ALACRITTY_SOCKET` → `Alacritty`; `KITTY_PID` or `KITTY_WINDOW_ID` → `kitty`; `WEZTERM_EXECUTABLE` or `WEZTERM_PANE` → `WezTerm`. Only then does it consult the generic `TERM_PROGRAM`:

| `TERM_PROGRAM` | Resolved name |
|---|---|
| `iTerm.app` | `iTerm2` |
| `WarpTerminal` | `Warp` |
| `Hyper` | `Hyper` |
| `Apple_Terminal` | `Terminal` |
| `ghostty` | `Ghostty` |
| `Alacritty` | `Alacritty` |

Any other `TERM_PROGRAM` value yields `None`. The resolved names are the canonical application names the platform layer needs for activation, which is why the emulator's own spelling is preserved (`kitty` lowercase, `iTerm2` rather than `iTerm.app`).

`detect_terminal_app()` is the env check plus a fallback: walk up from the current process through at most 20 ancestors, lowercasing each process name and comparing it for exact equality against `ghostty`, `iterm2`, `terminal`, `alacritty`, `kitty`, `wezterm-gui`, `wezterm`, `hyper`, `warp` — first hit wins, and `wezterm-gui` precedes `wezterm` so the GUI binary is not shadowed. The walk aborts (returning `None`) as soon as a process or its parent cannot be read, which is also how it terminates at pid 1.

Inside tmux both layers fail by design: the server reparents panes away from the emulator and strips its variables, so the hosting emulator is genuinely not discoverable. That is the gap the settings segment's configured fallback exists to fill.

Note that discovery itself calls `detect_terminal_from_env()`, not `detect_terminal_app()` — the process walk would climb the *daemon's* ancestors, which say nothing about a session discovered elsewhere on the machine. `detect_terminal_app()` is used by the `session-add` subcommand, which runs inside the session, to feed the settings resolver.

## Git branch resolution

`resolve_git_branch(cwd)` shells out to `git rev-parse --abbrev-ref HEAD` with the working directory set to the session's cwd, returning the trimmed stdout. It yields `None` when git cannot be spawned, when the command exits non-zero (not a repository, missing directory), or when the output is empty. A detached HEAD returns the literal `"HEAD"`, which is what git prints — discovery reports it verbatim rather than inventing a nicer rendering.

The same function enriches sessions registered through `/session-add`, so branch semantics are identical however a session enters the map.

## Segment boundaries

- **daemon** owns *when* discovery runs (once, before the reaper and poller are spawned) and how its results are merged into the session map; this segment owns what a discovery pass returns.
- **session-state** owns transcript state inference and its rules; discovery only applies them to each session it builds. Anchor semantics, including the `prev = None` baseline that discovery leaves behind, are specified there (`SESS-*`).
- **transcripts** owns the mechanical JSONL readers this segment calls (`read_last_message_uuid`, inference's tail read).
- **pane-reading** owns the pane reading this segment takes for each discovered session with a pane (`PANE-*`).
- **reaper** reuses this segment's process enumeration for its liveness sweeps; the sweep cadence, liveness test, and grace period are its own (`REAP-*`).
- **cli** calls `find_claude_ancestor` to learn which process a hook ran under; what it sends is its own (`CLI-*`).
- **settings** owns the terminal *precedence resolver* (`get_terminal_app`) that consumes this segment's auto-detection as its highest-priority input, along with the `BOTSIGNAL_TERMINAL` and config-file fallbacks (`CFG-*`).
- **session-registry** owns the `Session` model these results populate; this segment specifies only which fields discovery fills and from where.
- **platform** owns the tmux focus and activation that consume `tmux_pane` and `terminal_app`.

## Relies on

- A discovered session's permission mode comes from the pane reading's status-bar mode (`pane-reading` § Permission mode from the status bar, PANE-020, PANE-021). Pinned by `a_discovered_session_takes_state_and_mode_from_one_pane_reading` in `tests/pane_state_source_tests.rs`, which classifies a fixture capture.
- Discovered sessions are built as registry records, with an unknown pid left null (`session-registry` § The `Session` record, REG-001). Pinned by `processes_sharing_a_directory_leave_the_pid_null` in `tests/discovery_pid_tests.rs`.
- A discovered session's first anchor is the uuid the anchor read returns, and null for its other two outcomes (`transcripts` § Return values, TRANS-006, TRANS-007, TRANS-019, TRANS-025). Pinned by the tests in `tests/anchor_discovery_tests.rs`.

## Decisions & Alternatives

| Decision | Chosen | Alternatives Considered | Rationale |
|----------|--------|------------------------|-----------|
| Startup detection mechanism | OS process inspection, sole path | tmux `pane_current_command` string matching | The Claude CLI reports its version string as the pane command, so name matching silently missed live sessions. Process inspection also finds sessions outside tmux at all. |
| Claude-process test | exe filename `claude`, then kernel process name `claude` | exe filename only; command-line matching | Native installs run a versioned binary (`.../versions/2.1.92`), so the exe filename is not `claude` while the kernel name still is. The exe check stays first because it is the more specific signal. |
| Detecting a failed process listing | The current process is missing from it | The refresh returned a count of 0; no processes in the map; call the operating system directly for an error code | `sysinfo` exposes no error, so failure has to be inferred. The current process is always running, which makes its absence proof whatever the cause, including a listing that lost entries. Direct system calls would add platform-specific unsafe code to learn a reason nothing acts on. |
| Result of a failed listing | `None`, logged at `debug` where it is detected | An error type; an empty list plus a separate flag | There is no reason to carry, so an error type would hold nothing. A flag can be ignored, while `Option` makes every caller decide. |
| Reporting a failed listing | Each daemon caller writes to stderr and names the consequence | A `warn` log where the failure is detected | `RUST_LOG` can discard a log line, which would leave an empty session map or a stalled reaper unexplained. Only the caller knows what follows from the failure. |
| Startup discovery after a failed listing | Two more attempts, 100 ms apart, then no sessions and a report on stderr | A single attempt; retry until it works; refuse to start | Discovery runs only once, so one unlucky listing would hide every running session until its `SessionStart` hook fired again, with its other hooks failing with a 404 meanwhile. Two retries cover a passing cause and delay startup by at most about 0.2 seconds. A lasting cause would block startup forever or stop it, although a daemon with an empty map still serves sessions that start later. |
| Child-process handling | Drop any Claude process whose parent is also a Claude process | Keep all; dedup them later | The runtime self-spawns a child; parent and child share a cwd and would compete for the same transcript, producing a phantom second session. |
| Pid on a discovered session | Recorded only when no other process shares its candidate transcripts | Always record the assigned process's pid; never record it | Assignment among processes sharing a directory is a recency guess, and a wrong pid makes the reaper delete a live session. Without one, a dead session may linger, which is the milder error. |
| Transcript↔process matching | Real project path from `sessions-index.json`, encoded directory name as fallback | Encoded name only | [inferred] The index carries the unambiguous absolute path; the encoding is lossy and only worth using when the index is unavailable. |
| Subdirectory matching | cwd may be a proper subdirectory of the project path | Exact cwd equality only | A session started in a subdirectory of the project still writes to the project's transcript directory; requiring the remainder to begin with `/` keeps sibling directories with a shared name prefix from matching. |
| Fallback trigger | Encoded matching runs only when direct matching returns nothing | Always union both | [inferred] The encoded comparison is the lossy one; letting it add candidates alongside good direct matches would import collisions into cases that did not need it. |
| Transcript age filter | Keep transcripts modified after `start - 5s` | No filter; exact start-time cutoff | Old transcripts in the same directory belong to finished sessions. The grace absorbs whole-second process start times and first-write ordering; a strict cutoff drops the brand-new session's own transcript. |
| Multi-process assignment | Newest process claims the newest unclaimed transcript | First-come by pid order; assign all candidates to all processes | [inferred] Neither side names the other, so recency is the only available correlation, and it is right in the common case of a new session in a directory that already had one. |
| Unmatched processes | Dropped from the result | Emit a transcript-less session | [inferred] Such a session would have no state, no permission mode, and no anchor, and it would stay listed for as long as its process ran. |
| `terminal_app` for tmux sessions | Literal sentinel `"tmux"` | Record the real emulator and a separate `in_tmux` flag | The value drives click-to-focus routing: `"tmux"` means focus a pane, anything else means activate an application. The emulator to activate is resolved separately from settings. |
| Terminal detection order | Terminal-specific env vars, then `TERM_PROGRAM`, then process-tree walk | Process walk first | Terminal-specific variables are set only by the emulator that owns them, so they are unambiguous; `TERM_PROGRAM` is generic and sometimes inherited; the process walk is the least reliable and most expensive. |
| Process-walk depth | Searches for a terminal or a Claude process are capped at 20 ancestors | Unbounded walk to pid 1 | [inferred] A bound guarantees termination regardless of what the process table reports; no real terminal sits 20 levels above a session. |
| Terminal detection at discovery | `detect_terminal_from_env()` only | `detect_terminal_app()` (env + process walk) | Walking the *daemon's* ancestors says nothing about a session discovered elsewhere; the env read is at least a plausible guess for same-terminal sessions and is far cheaper. |
| Branch resolution | Shell out to `git rev-parse` per session | Parse `.git/HEAD`; link a git library | [inferred] One short-lived process per discovered session at startup is cheap, and git's own answer stays correct for worktrees, submodules, and detached heads without reimplementation. |

## Open Questions & Future Decisions

1. **Should discovery detect the terminal of the discovered session rather than of the daemon?** Reading another process's environment is possible but neither cheap nor uniform across operating systems; today's answer is knowingly approximate.
2. **Should the pane lookup walk the ancestor chain?** Matching the pane shell pid against the process's *parent* pid alone fails for any wrapper between shell and Claude; walking up until a pid appears in the pane map would cover it, at the risk of attributing a nested session to an ancestor's pane.
3. **Should a process that matched no transcript be surfaced at all?** Dropping it silently means a session the user can see in their terminal is absent from `/status` with no explanation anywhere.

## Technical Debt & Inconsistencies

- Discovery's `terminal_app` reads the daemon's environment, so every non-tmux session is labelled with the daemon's terminal regardless of where it actually runs.
- `encode_path` collapses `/` and `_` to the same character, so distinct project directories can encode identically and be matched to each other's transcripts.
- The pane map keys on pane shell pid versus the Claude process's parent pid; any wrapper-script or subshell launch silently yields `tmux_pane: None`, and `build_pane_pid_map()` returns an empty map indistinguishably for "tmux not installed", "tmux failed", and "no panes", with no logging on any path.
- Process start time has whole-second resolution, which the 5-second grace window papers over rather than addresses; the grace is a bare literal at the call site rather than a named constant.
- `deduplicate_sessions` returns results in newest-first order, not input order, so callers must join on pid — the current caller does, but the ordering is undocumented in the signature.
- The post-dedup transcript lookup searches every process's candidate list flattened together rather than the claiming process's own list. It is harmless only because session ids are unique across the tree.
- `enumerate_session_files` falls back from `sessions-index.json` to the encoded directory name silently: a malformed index is indistinguishable from an absent one, and the resulting "project path" is not a path at all, which quietly forces the lossy match branch.
- Test coverage is thin outside the pure functions. `is_claude_process` and the child-process pruning are exercised only end to end, with a stand-in Claude binary (`tests/claude_ancestor_tests.rs`); `build_pane_pid_map` and the pane/parent-pid join have no tests anywhere; `detect_terminal_from_env` is covered for the trigger variables `GHOSTTY_RESOURCES_DIR`, `ALACRITTY_LOG`, `KITTY_PID`, `WEZTERM_EXECUTABLE` and three `TERM_PROGRAM` values, leaving the alternate variables (`ALACRITTY_SOCKET`, `KITTY_WINDOW_ID`, `WEZTERM_PANE`), the unrecognized-`TERM_PROGRAM` case, the specific-over-`TERM_PROGRAM` precedence, and the entire process-tree walk unexercised.
- The `sessions-index.json` project-path test asserts only that the resulting path is non-empty, which the encoded-name fallback also satisfies — the behavior it is named for is not actually pinned.
- The tie-break when two processes report identical start times is unspecified and untested; it falls out of the sort's stability.

## Behavioral Quirks

- **`terminal_app: "tmux"` is a routing sentinel, not an emulator.** Consumers must special-case it; the real application to activate comes from settings.
- **A discovered session is not necessarily a discovered *process*.** Processes that lose the dedup race vanish without a trace, so `/status` can show fewer sessions than there are Claude processes running.
- **Matching is directory-scoped, not session-scoped.** Two sessions in one project directory are told apart only by transcript recency; a session that has not written since the other started can be assigned the wrong transcript.
- **Detached HEAD reports the branch as `"HEAD"`.** That is git's own output, passed through unchanged.
- **Discovery leaves the activity window without a baseline.** `prev_state_change_message_uuid` starts null for discovered sessions until the first observed transition; the consequence for the activity-window endpoint is specified in the session-state segment.
- **`~/.claude/projects` missing means zero sessions, not an error.** A machine with running Claude processes but no projects directory produces an empty, silent result — as does an unset `HOME`.

## References

- `discovery-specs.md` — this segment's EARS specs (`DISC-*`).
- `docs/intent/session-state/` — transcript inference and anchor semantics applied to discovered sessions (`SESS-*`).
- `docs/intent/reaper/` — the liveness sweep reusing this segment's process enumeration (`REAP-*`).
- `docs/intent/settings/` — the terminal precedence resolver consuming auto-detection (`CFG-*`).
- `docs/high-level-design.md` — tenets; discovery is the "rebuild, don't persist" mechanism.
- `src/process_discovery.rs`, `src/tmux.rs` (`build_pane_pid_map`, `resolve_tmux_context`).
