# Arrow: transcripts

The JSONL reading utilities every other segment builds on — the message preview, the newest-uuid read, and the inference tail read.

## Status

**MAPPED** - 2026-12-23. The LLD and EARS specs were drafted from a line-by-line reading of the readers in `process_discovery.rs`. No open gaps. A full audit has not been run.

## References

### HLD
- `docs/high-level-design.md` — the `transcripts` (TRANS) row of the segment table; mechanism 3 (transcript reading).

### LLD
- `docs/intent/transcripts/transcripts-design.md`

### EARS
- `docs/intent/transcripts/transcripts-specs.md` (21 specs)

### Tests
- `tests/transcript_tail_tests.rs` — what the preview and uuid readers return
- `tests/transcript_blocks_tests.rs` — which bytes they read, lines that cross blocks, and failed reads
- `tests/transcript_memory_tests.rs` — how much memory they hold
- `tests/status_last_lines_tests.rs`, `tests/ws_last_lines_tests.rs` — the preview as `/status` and `/ws` serve it
- `tests/infer_session_state_tests.rs` — covers the bounded-tail read indirectly, via the session-state segment
- `tests/anchor_discovery_tests.rs` — the newest uuid, and none, read through discovery (`TRANS-006`, `TRANS-007`)

### Code
- `src/process_discovery.rs` (`read_last_lines`, `read_last_message_uuid`, `visit_lines_from_end`, `report_failed_read`, `infer_session_state`)
- Consumers in `src/routes.rs` and `src/state_poller.rs`

## Architecture

**Purpose:** Read Claude Code's transcript JSONL from the end, cheaply and without ever holding a whole transcript as parsed JSON, so the readers stay usable on hot paths.

**Key Components:**
1. `read_last_lines` — the last 5 messages, in file order, distinguishing an empty file from a missing one.
2. `read_last_message_uuid` — the `uuid` of the last uuid-bearing entry, backing the state-change anchors.
3. `visit_lines_from_end` — the backward read both share: 128 KB blocks from the end of the file until the answer is complete.
4. `report_failed_read` — one stderr line per transcript path when a file that exists cannot be opened or read, shared with the activity window's own read.
5. The 128 KB tail seek used by `infer_session_state`, scanning the window's lines in reverse so a seek-truncated line is skipped as malformed.

## EARS Coverage

| Category | Spec IDs | Implemented | Deferred | Gaps |
|----------|----------|-------------|----------|------|
| Message preview (`last_lines`) | TRANS-001 to TRANS-005, TRANS-015, TRANS-016, TRANS-021 | 8 | 0 | 0 |
| Newest transcript uuid | TRANS-006 to TRANS-008 | 3 | 0 | 0 |
| Reading from the end | TRANS-012 to TRANS-014, TRANS-017 to TRANS-020 | 7 | 0 | 0 |
| Reporting a failed read | TRANS-022 to TRANS-024 | 3 | 0 | 0 |

**Summary:** 21 of 21 specs implemented; none deferred.

## Key Findings

1. **A transcript that holds no full answer is read back to its start every time** — fewer than 5 messages, or no uuid. There is no cap on bytes read, so a long transcript with few messages costs a full read on every `GET /status` and session-bearing `/ws` frame.
2. **A truncated final line is skipped with no signal** — correct for a transcript being appended to right now, but indistinguishable from a genuinely corrupt file. A transcript whose every line is garbage reads as "empty" to two readers and as `active` to the third (`SESS-017` in the session-state segment).
3. **An unreadable transcript looks exactly like an empty one** to `read_last_message_uuid`, which returns `None` for both. Only `read_last_lines` separates the two cases (`TRANS-004` versus `TRANS-005`). A transcript that exists but cannot be opened or read is reported on stderr (`TRANS-022`).
4. **A tail seek that splits a multi-byte character aborts the whole inference read** — reading the tail as a `String` fails and inference takes its `active` fallback rather than scanning the lines it could have read. Rare, transient, and invisible.
5. **The large-file test for inference asserts only the returned verdict, not that the read was bounded**, so a regression to a full-file read would pass it.
6. **These transcript utilities live in `process_discovery.rs`**, so the module name misdescribes half its contents.

## Work Required

### Must Fix
None.

### Should Fix
1. Make inference's large-file test assert how much was read, not just the verdict, so a regression to a full read fails.

### Nice to Have
2. Move the three transcript readers out of `process_discovery.rs` into a module named for what they do.
3. Distinguish "unreadable" from "empty" in `read_last_message_uuid`, as `read_last_lines` already does.
