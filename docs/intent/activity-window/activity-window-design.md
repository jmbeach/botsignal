---
parent: high-level-design
prefix: MSGS
---

# Activity Window

## Context and Current State

A client watching the WebSocket learns *that* a session went idle, but not *what happened* to make it go idle. `GET /status` carries only a few trailing transcript lines. This segment closes that gap with a single read-only endpoint — `GET /sessions/:session_id/messages-since-state-change` — that hands back the raw transcript entries of the session's most recent activity window: the user prompts, tool calls, tool results, and assistant output produced from the previous state transition through the current end of the transcript.

The design principle is deliberately blunt: **the daemon delimits the window, the client decides what matters inside it.** No entry type is filtered out, no shape is normalized, nothing is summarized. Entries are returned as parsed JSON values exactly as they appear in the transcript JSONL, in file order. A caller that only wants assistant text filters for it; a caller building a replay view wants the sidechain and system entries too, and gets them.

Implementation is `messages_since_state_change` in `src/routes.rs`, with the `read_jsonl_entries` and `parse_entries` helpers alongside it and the route registered in `src/lib.rs`. The handler is stateless apart from a brief lock to copy the session's `transcript_path` and `prev_state_change_message_uuid`; all file I/O happens after the lock is released.

## Window resolution

The window is anchored on `prev_state_change_message_uuid` — the *lagging* anchor of the pair maintained by the session-state segment (`SESS-001`), not `last_state_change_message_uuid`. This is the load-bearing detail of the whole segment, and it reads counter-intuitively: "messages since the last state change" is served by the *previous* anchor.

The reason is that the newest anchor is captured *at* the transition, so it names the very message that caused the transition — the assistant's closing reply, the permission prompt, the interrupted user turn. Reading strictly after that anchor returns only what was appended afterwards, which in practice is often nothing but a `system` `away_summary` line. Reading from the previous transition's anchor instead brackets the entire stretch of activity that led up to the current state, trigger message included.

There is no upper cutoff. The window ends at end-of-file as of the moment of the request, not at `last_state_change_message_uuid`. Anything the session appended between the transition and the request is included. A client polling the endpoint twice for the same state therefore sees a growing list, which is the intended behavior for a session still writing.

Resolution proceeds in this order:

1. Look up the session. Unknown `session_id` → `404 Not Found`. This is the only non-`200` outcome the handler produces.
2. Read the transcript file whole and parse each non-empty line as JSON. A line that is not valid UTF-8 or not valid JSON is dropped and reading continues. A file that cannot be opened, or a read that fails at any point, makes the transcript unreadable (see Failed reads).
3. If there is no transcript path, or the transcript is unreadable → `anchor_found: false` with empty `messages` (`anchor_uuid` still echoes whatever anchor was recorded). This comes before the anchor is considered, so it applies whether or not one is recorded.
4. If `prev_state_change_message_uuid` is `null` → `anchor_uuid: null`, `anchor_found: false`, and **every** entry in the transcript as `messages`. A session that has not yet been observed transitioning twice has no window boundary, so its whole transcript is its activity window.
5. Otherwise scan forward for the first entry whose `uuid` field equals the anchor. Found → `anchor_found: true` and every entry after that index. Not found (a rotated or truncated transcript) → `anchor_found: false` with empty `messages`.

## Failed reads

A transcript can open and then fail while being read. A path that names a directory does so on the first read; a disk error can do so anywhere. The first failed read ends the reading, because the next attempt may fail in the same way forever, and a request that never finishes also ties up one of the daemon's server threads.

A failure at any point makes the whole transcript unreadable: entries already read are discarded, even when the anchor is among them. The file is read forward, so the entries lost to a failure are the newest ones, and a response holding the rest with `anchor_found: true` would look like a complete window.

A failed read is not routine, and neither is a file that exists but cannot be opened, for example because permission is denied. The response looks the same as for a missing file, so either failure is reported on stderr through the report the transcript readers share, which prints one line per transcript path. If another reader has already reported the path, this endpoint prints nothing more. A file that does not exist is not reported, because a new session's transcript may not have been written yet. Neither is a dropped line: the last line of a live transcript is routinely half-written.

Nothing is remembered between requests except that the path has been reported. The next request reads the file again and returns the full window if the read succeeds. A file that is cut shorter during a read has not failed; the window ends where the file now ends.

## Response contract

```json
{
  "session_id": "string",
  "anchor_uuid": "string | null",
  "anchor_found": "boolean",
  "messages": ["object"]
}
```

| Field | Type | Meaning |
|---|---|---|
| `session_id` | `string` | Echo of the path parameter. |
| `anchor_uuid` | `string \| null` | The `prev_state_change_message_uuid` used to resolve the window; `null` when the session has none recorded. |
| `anchor_found` | `boolean` | Whether `anchor_uuid` was located in the transcript. `false` covers all three fallbacks: no anchor recorded, anchor absent from the file, and transcript missing or unreadable. |
| `messages` | `array<object>` | Raw transcript JSONL entries in file order — every entry after the anchor when found, every entry in the file when no anchor is recorded, empty in the other two fallbacks. |

Example, for a session that has just gone idle:

```json
{
  "session_id": "abc-123",
  "anchor_uuid": "9f2c1e3a-...-uuid",
  "anchor_found": true,
  "messages": [
    { "uuid": "...", "type": "user" },
    { "uuid": "...", "type": "assistant", "role": "assistant" },
    { "type": "system", "subtype": "away_summary" }
  ]
}
```

`anchor_found` is a diagnostic, not a success flag — three of the four `200` outcomes carry `false`, and two of those three are perfectly normal (a freshly registered session, a session whose transcript has not yet been written). Clients should branch on `messages` and treat `anchor_found: false` as "the window is approximate", not "the request failed".

## Entries are returned unfiltered

Everything the transcript holds between the anchor and end-of-file comes back:

- Entries with no `uuid` at all (`permission-mode`, `file-history-snapshot`, and other bookkeeping records).
- `system` entries, including the `away_summary` lines Claude Code appends after a turn ends.
- Entries with `isSidechain: true` — subagent traffic is part of the activity window.
- Assistant entries mid-stream, tool-use blocks, and tool results, in whatever shape the transcript writes them.

Only the anchor line itself is excluded, and only lines that are empty or not valid JSON are dropped. The endpoint never inspects `type`, `role`, or `isSidechain` for any purpose other than passing them through.

## Segment boundaries

- **session-state** owns the anchor pair — both fields, their shift rule (`prev ← last` on every real transition), their initialization at registration, and their appearance in `GET /status` (`SESS-001`). This segment only *reads* `prev_state_change_message_uuid` and specifies what the endpoint does with it.
- **transcripts** owns the general-purpose JSONL utilities (message preview, last-uuid scan, inference's tail window) and the report of a failed read. The full-file `read_jsonl_entries` helper used here is private to the endpoint and does not belong to that shared toolkit.
- **session-registry** owns the `Session` model and `transcript_path`; this segment treats a missing path as an unreadable transcript.
- **websocket** owns the real-time state feed this endpoint is designed to pair with: a client subscribes to `/ws` for transition events and calls this endpoint to fetch the window each event closed.
- **auth** owns the Bearer requirement that gates this route along with every other.

## Relies on

- The window starts at the older of the two state-change anchors (`session-state` § State-change anchors, SESS-001). Unpinned: the endpoint's tests set the anchors themselves instead of driving transitions.
- The transcript to read is the one named by the session record (`session-registry` § The `Session` record, REG-001). Pinned by `messages_since_reads_prev_anchor_not_last` in `tests/messages_since_state_change_tests.rs`.
- A transcript that exists but cannot be opened or read is reported through the report all transcript readers share (`transcripts` § Reporting a failed read, TRANS-022, TRANS-023). Pinned by `a_failed_read_shares_the_once_per_path_report` in `tests/messages_since_state_change_tests.rs`.

## Decisions & Alternatives

| Decision | Chosen | Alternatives Considered | Rationale |
|----------|--------|------------------------|-----------|
| Window start | The *previous* transition's anchor (`prev_state_change_message_uuid`) | A single anchor captured at the transition | Manual testing of the single-anchor design showed it returns the wrong window: the message that triggered the transition becomes the anchor and is excluded, leaving callers with only post-transition entries — often just an `away_summary` line. The lagging anchor captures the activity that led up to the current state. |
| Window end | End-of-file at request time; no upper cutoff | Stop at `last_state_change_message_uuid` | Entries appended after the transition (away summaries, late tool results) are part of what the caller wants to see, and an upper cutoff would hide them. |
| Payload shape | Raw JSONL entries, unfiltered and unnormalized | Filter to user/assistant messages; normalize into a message schema | Clients know best which entry types they care about; any server-side filter would have to be re-litigated per consumer. Handing over everything keeps the endpoint stable as Claude Code's transcript format evolves. |
| Failure signalling | All four resolution outcomes return `200`; `anchor_found` distinguishes them | Distinct status codes (e.g. `404` or `409` for a missing anchor) | An unresolvable anchor is a normal condition — new sessions have none, and rotated transcripts happen — so it is reported in-band rather than as an error. |
| A read that fails partway | Treat the transcript as unreadable: `anchor_found: false`, no messages | Return the entries read before the failure, as the message preview does | The preview reads backward, so what it keeps is the newest messages. This read goes forward, so a partial window would lack its newest entries with nothing in the response to say so. The cost is that readable entries are withheld. |
| No anchor recorded → all entries | Return the whole transcript with `anchor_found: false` | Return empty | A session with no recorded transition has no boundary to cut on; its whole transcript *is* its activity window, and returning nothing would make the endpoint useless for freshly discovered sessions. |
| Read strategy | Parse the entire transcript into memory per request | Reverse-scan from the tail; stream the response | [inferred] The anchor may sit arbitrarily far back, and the handler must return entries in file order; a forward full-file parse is the straightforward implementation. This is the segment's main scaling exposure (see Technical Debt). |
| Anchor match | First entry whose `uuid` equals the anchor wins | Last matching entry | [inferred] UUIDs are expected to be unique within a transcript, so the scan stops at the first hit rather than paying for a full pass. |
| Lock discipline | Copy `transcript_path` and the anchor under the lock, then release before any file I/O | Hold the session lock across the read | [inferred] Transcripts can be multi-megabyte; holding the shared session mutex across the read would stall every other handler and both background loops. |

## Open Questions & Future Decisions

1. **Should `anchor_found: false` be split?** One flag covers three situations with two different payloads (empty for "no transcript" and "anchor missing", full transcript for "no anchor recorded"). A client cannot tell a rotated transcript from an unreadable one, and both look like the ordinary new-session case. A discriminated `reason` field, or distinct flags, would let callers react differently.
2. **Should the window be bounded?** There is no size cap, entry limit, or pagination. For a long-running session whose state has not changed in hours, the response is effectively the whole transcript. A `limit`/`after` pair, or a byte cap with a truncation flag, would bound the worst case — but any cutoff has to preserve the "entries appended after the transition" guarantee that motivated the unbounded design.
3. **What should a malformed line mean?** Lines that are not valid UTF-8 or JSON are dropped silently. A transcript being actively written commonly ends in a partial line, so dropping is right for the tail — but a corrupt line in the middle of the window disappears with no signal, and the caller has no way to know the window has a hole.
4. **Should the endpoint report the upper anchor too?** Returning `last_state_change_message_uuid` alongside `anchor_uuid` would let a client locate the transition point inside the returned window without re-deriving it.

## Technical Debt & Inconsistencies

- The whole transcript is read and parsed into memory on every request, with no size cap and no pagination. The other transcript readers read backward from the end and keep only a bounded number of entries.
- `anchor_found: false` conflates three distinct conditions whose payloads differ (empty, empty, and the full transcript), so the flag alone does not tell a client what it received.
- The file is read on the server's async threads, so a read that blocks holds one up. A path that names a pipe with no writer would block in opening it.
- Authentication is never exercised for this route — the tests build the router without the auth layer, so the Bearer requirement is asserted only indirectly through the auth segment's own tests.
- A session with `transcript_path: None` shares a branch with an unreadable transcript, and no test covers it.
- Duplicate-uuid semantics are undefined by test — the code takes the first match, but nothing pins that down.

## Behavioral Quirks

- **The anchor field name reads backwards.** The endpoint that serves "messages since the last state change" reads `prev_state_change_message_uuid`. Reading `last_…` instead would produce a nearly empty response, and the mistake is silent.
- **`anchor_found: false` with a full transcript is the normal case for new sessions.** A session's first registration, or its discovery, leaves `prev` as `null`, so calls return everything it has until its anchors have shifted — not an error, and not empty.
- **The response grows between identical calls.** Because there is no upper cutoff, calling twice while the session keeps writing returns more entries the second time, even with no intervening state change.
- **`anchor_uuid` is echoed even when the transcript could not be read.** A response can carry a non-null `anchor_uuid` with `anchor_found: false` and no messages; the anchor field describes what the daemon recorded, not what it located.
- **A rotated transcript looks like a completed empty window.** When the anchor predates a rotation, the caller gets `200` with no messages, which is indistinguishable from "nothing happened" unless `anchor_found` is checked.

## References

- `activity-window-specs.md` — this segment's EARS specs (`MSGS-*`).
- `docs/intent/session-state/` — the anchor pair and its shift rules (`SESS-001`).
- `docs/intent/websocket/` — the real-time transition feed this endpoint pairs with.
- `docs/high-level-design.md` — the goal this segment serves: "retrieve the transcript window since the previous state change without parsing whole transcripts".
- `src/routes.rs` (`messages_since_state_change`, `read_jsonl_entries`, `parse_entries`), `src/lib.rs` (route registration).
