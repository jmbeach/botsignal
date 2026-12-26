# Arrow: activity-window

The `GET /sessions/:session_id/messages-since-state-change` endpoint — the transcript window between the previous state change and now.

## Status

**MAPPED** - 2026-08-02. The LLD and 3 EARS specs were drafted from a line-by-line reading of `messages_since_state_change`. No open gaps and no deferred specs, but the spec count understates the surface: `MSGS-001` encodes five distinct response branches in one clause. Spec-to-test verification has not been run.

## References

### HLD
- `docs/high-level-design.md` — the `activity-window` (MSGS) row of the segment table; the goal "retrieve the transcript window since the previous state change without parsing whole transcripts".

### LLD
- `docs/intent/activity-window/activity-window-design.md`

### EARS
- `docs/intent/activity-window/activity-window-specs.md` (3 specs)

### Tests
- `tests/messages_since_state_change_tests.rs`

### Code
- `src/routes.rs` (`messages_since_state_change`, `read_jsonl_entries`)
- `src/lib.rs` (route registration)

## Architecture

**Purpose:** Let a client ask "what has happened since this session last changed state?" without downloading and parsing the whole transcript itself.

**Key Components:**
1. Anchor resolution — the session's `prev_state_change_message_uuid`, located by scanning the transcript for a matching `uuid`.
2. `read_jsonl_entries` — parses the transcript, silently skipping lines that fail to parse.
3. The response — `{session_id, anchor_uuid, anchor_found, messages}`, with `messages` returned raw and unfiltered from the anchor to the end of file.

## EARS Coverage

| Category | Spec IDs | Implemented | Deferred | Gaps |
|----------|----------|-------------|----------|------|
| Endpoint contract | MSGS-001 | 1 | 0 | 0 |
| Window extent | MSGS-002 | 1 | 0 | 0 |
| Payload fidelity | MSGS-003 | 1 | 0 | 0 |

**Summary:** 3 of 3 active specs implemented; none deferred; no open gaps.

## Key Findings

1. **The one read that holds a whole transcript in memory** — the whole transcript is read and parsed into memory on every request, with no size cap and no pagination. The other transcript readers read from the end and hold at most one block, one incomplete line, and the entries they return.
2. **`MSGS-001` is five specs wearing one number** — it covers the happy path, the absent/unreadable transcript, the null anchor, the recorded-but-unlocatable anchor, and the unknown session in a single clause. That makes the coverage table above read as complete when only some of those branches are tested.
3. **`anchor_found: false` conflates three distinct conditions** whose payloads differ (empty, empty, and the *full* transcript), so the flag alone does not tell a client what it received.
4. **Two distinct fallbacks share one code path** — a session with `transcript_path: None` and a session whose file cannot be opened fold into the same branch, and only the unreadable-file case is tested.
5. **The anchor field name reads backwards** — this endpoint reads `prev_state_change_message_uuid`; reading `last_…` would produce a nearly empty response, and the mistake is silent. See `session-state.md`.
6. **`anchor_found: false` with a full transcript is the normal case for new sessions** — registration and discovery leave `prev` as `null`, so the first call for any session returns everything it has.
7. **The response grows between identical calls** — with no upper cutoff, calling twice while the session keeps writing returns more entries the second time, with no intervening state change (`MSGS-002`).
8. **Authentication is never exercised for this route** — the tests build the router without the auth layer, so the Bearer requirement asserted by `AUTH-012` is covered only indirectly through the auth segment's own tests.
9. **Malformed-line behaviour is unspecified** — `read_jsonl_entries` silently skips unparseable lines and no spec or test covers a transcript with malformed lines mixed into the window.
10. **Duplicate-uuid semantics are undefined by test** — the code takes the first match, but nothing pins that down.

## Work Required

### Must Fix
1. Bound the read. A cap or pagination on `read_jsonl_entries`, since a long-running session's transcript can reach many megabytes and this endpoint parses all of it per request.

### Should Fix
2. Split `MSGS-001` into one spec per response branch, so the coverage table reflects which branches are actually pinned.
3. Separate the `transcript_path: None` and unreadable-file branches, and test both.
4. Distinguish the three `anchor_found: false` conditions in the response, so a client can tell "full transcript" from "nothing found".
5. Specify and test malformed-line behaviour in the window.

### Nice to Have
6. Exercise this route through the authenticated router at least once, rather than relying on the auth segment's coverage.
7. Pin the duplicate-uuid rule (first match wins) with a test.
