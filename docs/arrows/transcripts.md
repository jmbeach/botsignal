# Arrow: transcripts

The JSONL reading utilities every other segment builds on — tail read, newest-uuid read, and permission-mode parse.

## Status

**MAPPED** - 2026-08-02. The LLD and 14 EARS specs were drafted from a line-by-line reading of the four readers in `process_discovery.rs`. One open gap (TRANS-013), an efficiency requirement the segment's own design intent implies but the code does not meet. Spec-to-test verification has not been run.

## References

### HLD
- `docs/high-level-design.md` — the `transcripts` (TRANS) row of the segment table; the transcript-inference safety-net mechanism these utilities implement.

### LLD
- `docs/intent/transcripts/transcripts-design.md`

### EARS
- `docs/intent/transcripts/transcripts-specs.md` (14 specs)

### Tests
- `tests/transcript_tail_tests.rs` — `read_last_lines`
- `tests/parse_permission_mode_tests.rs` — `parse_permission_mode`
- `tests/infer_session_state_tests.rs` — covers the bounded-tail read indirectly, via the session-state segment
- `read_last_message_uuid` has no direct test file; it is exercised only through the anchor tests in `tests/anchor_*.rs`

### Code
- `src/process_discovery.rs` (`read_last_lines`, `read_last_message_uuid`, `parse_permission_mode`, `infer_session_state`)
- Consumers in `src/routes.rs` and `src/state_poller.rs`

## Architecture

**Purpose:** Read Claude Code's transcript JSONL from the end, cheaply and without ever holding a whole transcript as parsed JSON, so the readers stay usable on hot paths.

**Key Components:**
1. `read_last_lines` — the last 5 valid JSON entries, in file order, distinguishing an empty file from a missing one.
2. `read_last_message_uuid` — the `uuid` of the last uuid-bearing entry, backing the state-change anchors.
3. `parse_permission_mode` — the `permissionMode` of the last `user`-type entry carrying one.
4. The 128 KB tail seek used by `infer_session_state`, scanning the window's lines in reverse so a seek-truncated line is skipped as malformed.

## EARS Coverage

| Category | Spec IDs | Implemented | Deferred | Gaps |
|----------|----------|-------------|----------|------|
| Transcript tail read (`last_lines`) | TRANS-001 to TRANS-005 | 5 | 0 | 0 |
| Newest transcript uuid | TRANS-006 to TRANS-008 | 3 | 0 | 0 |
| Permission mode | TRANS-009 to TRANS-011 | 3 | 0 | 0 |
| Read efficiency | TRANS-012 to TRANS-014 | 2 | 0 | 1 |

**Summary:** 13 of 14 specs implemented; 1 open gap; none deferred.

## Key Findings

1. **`read_last_message_uuid` scans the entire transcript on every real state transition and every discovered session** — the one full-file read on a hot path, sitting immediately beside inference's 128 KB tail. Unlike `parse_permission_mode`, whose full scan is defensible on semantics, it has no reason to be one (`TRANS-013`).
2. **`read_last_message_uuid` has no direct test anywhere** — no coverage of a malformed tail, an empty file, a file with no trailing newline, or a file with no uuid-bearing entries. Its behaviour is exercised only indirectly through the anchor tests, which is the weakest coverage in the segment attached to the only unbounded reader.
3. **The doc comment on `infer_session_state` states a 16 KB tail; the code reads 128 KB** — and `TRANS-012` documents 128 KB, so the comment is the outlier.
4. **A truncated final line is skipped with no signal** — correct for a transcript being appended to right now, but indistinguishable from a genuinely corrupt file. A transcript whose every line is garbage reads as "empty" to three readers and as `active` to the fourth (`TRANS-017` in the session-state segment).
5. **An unreadable transcript looks exactly like an empty one** to `read_last_message_uuid` and `parse_permission_mode`, which both return `None`. Only `read_last_lines` separates the two cases (`TRANS-004` versus `TRANS-005`).
6. **A tail seek that splits a multi-byte character aborts the whole inference read** — reading the tail as a `String` fails and inference takes its `active` fallback rather than scanning the lines it could have read. Rare, transient, and invisible.
7. **`read_last_lines` returns entries oldest-first** despite the name suggesting a tail, so callers rendering a preview get chronological order without reversing.
8. **The skip-and-cap interaction is untested** — no test pins whether the 5-entry limit counts valid entries or raw lines when malformed lines are interleaved near the end. The code counts valid entries (`TRANS-003`).
9. **The large-file test asserts only the returned verdict, not that the read was bounded**, so a regression to a full-file read would pass it.
10. **These transcript utilities live in `process_discovery.rs`**, so the module name misdescribes half its contents.

## Work Required

### Must Fix
1. TRANS-013 — give `read_last_message_uuid` a bounded tail read, matching `infer_session_state`. It runs on every state transition today.

### Should Fix
2. Give `read_last_message_uuid` direct tests: malformed tail, empty file, no trailing newline, no uuid-bearing entries.
3. Make the bounded-read tests assert boundedness (bytes read or a sentinel far from the tail), not just the returned value, so a regression to a full read fails.
4. Correct the `infer_session_state` doc comment to 128 KB.
5. Pin the skip-and-cap interaction in `read_last_lines` with a test that interleaves malformed lines near the end.

### Nice to Have
6. Move the four transcript readers out of `process_discovery.rs` into a module named for what they do.
7. Distinguish "unreadable" from "empty" in `read_last_message_uuid` and `parse_permission_mode`, as `read_last_lines` already does.
