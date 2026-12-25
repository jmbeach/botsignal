# Arrow: discovery

Process and session-file enumeration, matching a Claude process to its transcript, deduplication, and terminal detection.

## Status

**MAPPED** - 2026-12-23. The LLD and 34 EARS specs were drafted from a line-by-line reading of `process_discovery.rs` and the tmux helpers. No open gaps and no deferred specs, but a large share of the specs describe code with no test coverage at all. Spec-to-test verification has not been run.

## References

### HLD
- `docs/high-level-design.md` — the `discovery` (DISC) row of the segment table; mechanism 4 (process/pane discovery) and the "rebuild, don't persist" tenet.

### LLD
- `docs/intent/discovery/discovery-design.md`

### EARS
- `docs/intent/discovery/discovery-specs.md` (34 specs)

### Tests
- `tests/process_discovery_tests.rs` — matching and session-file enumeration
- `tests/process_discovery_dedup_tests.rs` — the newest-first assignment rule
- `tests/git_branch_tests.rs` — `DISC-019` / `DISC-020`
- `tests/terminal_env_detection_tests.rs`, `tests/terminal_term_program_tests.rs` — `DISC-021` / `DISC-022`
- `tests/scan_tmux_panes_removal_tests.rs` — source-level check that `scan_tmux_panes` is gone (`DISC-011`)
- `tests/claude_ancestor_tests.rs` — `find_claude_ancestor` over real process trees, and enumeration keeping the outer process of a nested pair
- `tests/pane_state_source_tests.rs` — state and permission mode of a discovered session from one pane reading (`DISC-017`)
- `tests/session_add_context_tests.rs` — branch resolution through registration (`DISC-019` / `DISC-020`)
- `tests/terminal_precedence_tests.rs` — detected terminal against settings (`DISC-016`)
- `tests/discovery_pid_tests.rs` — when a discovered session carries a pid (`DISC-028` / `DISC-029`)
- `tests/process_listing_tests.rs` — a failed process listing told apart from an empty one, its log, and startup's retries (`DISC-030` to `DISC-033`)
- `tests/failed_listing_tests.rs` — the daemon starting after a real failed listing, macOS only (`DISC-033` / `DISC-034`)

### Code
- `src/process_discovery.rs`
- `src/tmux.rs` (`build_pane_pid_map`, `resolve_tmux_context`)
- `src/state_poller.rs` (`register_discovered`)

## Architecture

**Purpose:** Rebuild the session map from the machine itself, so a daemon started after its sessions still sees them and a restart needs no persisted state.

**Key Components:**
1. Process enumeration — Claude CLI processes by executable filename or kernel process name, dropping any whose parent is also Claude.
2. Session-file enumeration — every `*.jsonl` under `~/.claude/projects/*`, with project paths from `sessions-index.json` or the encoded directory name.
3. The matching chain — exact/prefix project-path match, then the lossy `encode_path` fallback, then a 5-second start-time grace filter.
4. `deduplicate_sessions` — newest process first, each claiming its most recently modified unclaimed transcript.
5. Enrichment — tmux pane by parent pid, tmux context, git branch, permission mode, `last_updated` from transcript mtime.
6. Terminal detection — terminal-specific env vars, then `TERM_PROGRAM`, then a 20-ancestor process-tree walk.

## EARS Coverage

| Category | Spec IDs | Implemented | Deferred | Gaps |
|----------|----------|-------------|----------|------|
| Process enumeration | DISC-001 to DISC-003, DISC-030 to DISC-032 | 6 | 0 | 0 |
| Session file enumeration | DISC-004 to DISC-005 | 2 | 0 | 0 |
| Matching a process to a transcript | DISC-006 to DISC-008 | 3 | 0 | 0 |
| Deduplication | DISC-009 to DISC-010 | 2 | 0 | 0 |
| Discovery result | DISC-011 to DISC-018, DISC-033 to DISC-034 | 10 | 0 | 0 |
| Git branch resolution | DISC-019 to DISC-020 | 2 | 0 | 0 |
| Terminal detection from the environment | DISC-021 to DISC-023 | 3 | 0 | 0 |
| Terminal detection by process tree | DISC-024 to DISC-025 | 2 | 0 | 0 |
| Session process identity | DISC-026 to DISC-029 | 4 | 0 | 0 |

**Summary:** 34 of 34 specs implemented; none deferred; no open gaps.

## Key Findings

1. **Test coverage stops at the pure functions.** `is_claude_process` and the child-process pruning are exercised only by one end-to-end test with a stand-in Claude binary (`tests/claude_ancestor_tests.rs`); `build_pane_pid_map` and the pane/parent-pid join have no tests anywhere — so `DISC-002`, `DISC-014` and the kernel-name fallback in `DISC-001` are marked implemented on the strength of reading the code alone. This is the largest reason the segment is MAPPED and not AUDITED.
2. **`encode_path` collapses `/` and `_` to the same character**, so distinct project directories can encode identically and be matched to each other's transcripts (`DISC-007`).
3. **Discovery's `terminal_app` reads the daemon's environment**, so every non-tmux session is labelled with the terminal the *daemon* runs in, regardless of where the session actually runs (`DISC-016`).
4. **The pane join is fragile and silent** — the pane map keys on pane shell pid against the Claude process's parent pid, so any wrapper script or subshell launch yields `tmux_pane: None`; and `build_pane_pid_map()` returns an empty map indistinguishably for "tmux not installed", "tmux failed", and "no panes", with no logging on any path.
5. **Two full passes per discovered session on the startup path** — `read_last_message_uuid` scans the whole transcript while inference reads a 128 KB tail.
6. **The `sessions-index.json` fallback is silent and lossy** — a malformed index is indistinguishable from an absent one, and the resulting "project path" is not a path at all, which quietly forces the lossy match branch. The test for `DISC-005` asserts only that the resulting path is non-empty, which the fallback also satisfies, so the behaviour it is named for is not pinned.
7. **Process start time has whole-second resolution**, which the 5-second grace window papers over rather than addresses; the grace is a bare literal at the call site (`DISC-008`).
8. **A discovered session is not necessarily a discovered process** — processes that lose the dedup race vanish without a trace, so `/status` can show fewer sessions than there are Claude processes running (`DISC-010`).
9. **Matching is directory-scoped, not session-scoped** — two sessions in one project directory are told apart only by transcript recency, so a session that has not written since the other started can be assigned the wrong transcript.
10. **`deduplicate_sessions` returns newest-first, not input order**, so callers must join on pid; the current caller does, but the ordering is undocumented in the signature. The tie-break for identical start times is unspecified and falls out of the sort's stability.
11. **The post-dedup transcript lookup searches every process's flattened candidate list** rather than the claiming process's own, harmless only because session ids are unique across the tree.

## Work Required

### Must Fix
1. Cover the untested core: `is_claude_process` beyond the one nested-pair case, `build_pane_pid_map`, and the pane/parent-pid join. Two specs and part of a third currently rest on untested behaviour.

### Should Fix
2. Make `encode_path` injective, or detect and report the collision, so two directories cannot claim each other's transcripts.
3. Log the three distinct empty-map outcomes in `build_pane_pid_map` separately.
4. Fix the `sessions-index.json` test to assert the indexed path rather than non-emptiness, and distinguish a malformed index from an absent one.
5. Stop labelling discovered sessions with the daemon's own terminal when it cannot be determined for the session.

### Nice to Have
6. Name the 5-second start-time grace as a constant, and pin the identical-start-time tie-break with a test.
7. Document `deduplicate_sessions`' newest-first ordering in its signature, or return input order.
8. Cover the untested terminal-detection branches: `ALACRITTY_SOCKET`, `KITTY_WINDOW_ID`, `WEZTERM_PANE`, the unrecognized-`TERM_PROGRAM` case, the specific-over-`TERM_PROGRAM` precedence, and the entire process-tree walk (`DISC-024`, `DISC-025`).
