## Context

Botsignal tails Claude Code transcript JSONL files and tracks per-session state (`active`, `idle`, `waiting_for_user`, `waiting_for_permission`). Today, state transitions broadcast a small `StateChanged` event plus the last five transcript lines (`Session.last_lines`). Clients that want the full set of messages produced between the previous and current state change have no path to obtain them.

Every entry in Claude Code's transcript JSONL files carries a stable `uuid` field. We can use that uuid as a durable anchor for "where the previous run ended" without having to track byte offsets (which would break on file rewrites).

## Goals / Non-Goals

**Goals:**
- Provide an HTTP endpoint that returns all transcript messages a session emitted as part of its most recent activity window — i.e., from the *previous* state transition through end-of-file.
- Use the message `uuid` as the anchor (not byte offset or timestamp) so the mechanism survives transcript rewrites.
- Keep the `StateChanged` broadcast payload unchanged (additive work only on the session model).

**Non-Goals:**
- Streaming or subscribing to messages in real time (WebSocket/SSE). Pull-only for now.
- Filtering by role/type. Endpoint returns raw JSONL entries; callers filter.
- Persisting history across daemon restarts (anchor lives in in-memory session state).
- Retrieving messages across multiple prior state windows (only the most recent).

## Decisions

### Decision 1: Anchor by message UUID, not byte offset or timestamp

Each JSONL line includes a `uuid` field that is stable across file rewrites and human-debuggable. A byte offset is cheaper but is invalidated if the transcript is rewritten or rotated. A timestamp requires scanning and has tie-breaking issues.

Alternatives considered:
- **Byte offset**: fastest to resolve, but brittle if the transcript compacts.
- **Timestamp**: requires full scan and has granularity issues if multiple messages share a timestamp.

### Decision 2: Lagging two-anchor model [SESS-001]

A first-pass design captured a single anchor at the moment of the state change and returned messages strictly after it. Manual testing showed this is the wrong window: the message that *triggered* the transition (e.g., the assistant reply that caused state → idle) lands AT the anchor and is therefore excluded — callers see only what gets appended after the transition (often just a `system away_summary` line), not the activity that led up to it.

This change uses a **lagging two-anchor model**:

- `last_state_change_message_uuid` — the uuid of the most recent uuid-bearing transcript entry at the moment of the *most recent* transition. Internal bookkeeping; not used directly by the endpoint.
- `prev_state_change_message_uuid` — the value `last_state_change_message_uuid` held *before* the most recent transition. This is the anchor the endpoint reads from.

On every real `current_state` transition, the daemon does:
```
prev = current   // shift the previous "current" down to "prev"
current = read_last_message_uuid(transcript)   // re-capture
```

The endpoint reads from `prev` with no upper cutoff, returning every transcript entry from the line after `prev` through end-of-file at fetch time. This naturally includes the message that triggered the most recent transition plus the entire activity window that preceded it, *plus* any late-arriving entries appended after the transition (e.g. the `system away_summary`) — nothing is lost to a hard upper bound.

Idempotent same-state `/notify` and `/state-update` calls advance neither field. The shift happens atomically with the `current_state` write under the existing session mutex (Decision 10).

### Decision 3: Resolve messages by linear scan of the JSONL

Transcript files are modest and already read end-to-end elsewhere. The endpoint reads the transcript, walks the lines, and once it finds the `prev` anchor uuid, collects every subsequent line through end-of-file. If the anchor is never found (transcript rotated or truncated), respond with an empty list plus `anchor_found: false` so callers can decide how to handle it. There is no upper cutoff at `last_state_change_message_uuid` — the next transition will close this window by shifting both anchors.

### Decision 4: New endpoint path `GET /sessions/:session_id/messages-since-state-change` [MSGS-001]

Keeps the existing session endpoints unchanged. Response shape:
```json
{
  "session_id": "...",
  "anchor_uuid": "abc-123" | null,
  "anchor_found": true,
  "messages": [ /* raw JSONL entries */ ]
}
```

Alternatives considered: extending `GET /status` — rejected because it would bloat every status poll with potentially large message arrays for every session.

### Decision 5: Default response limit

Cap the response at a sensible default (proposed: **500** messages from the tail of the post-anchor window) to protect clients and the daemon from runaway transcripts. Callers can override via a `?limit=N` query param. When the cap is hit, response includes `truncated: true` and the messages returned are the most recent N (so clients can still see the latest activity); a future iteration can add `?after_uuid=` for pagination through the full window.

Response shape gains:
```json
{
  "truncated": false,
  "limit": 500,
  ...
}
```

## Risks / Trade-offs

- **Large message payloads**: long runs between state changes can produce many messages (including tool results with large content). → Apply a sensible default cap (see Decision 5) and let callers override via a `limit` query param. Callers are expected to pull on demand; no auto-broadcast.
- **Anchors lost after daemon restart**: the anchors live in memory. After restart, neither has been observed for the new daemon process. → On restart/rediscovery, initialize `last_state_change_message_uuid` to the current last transcript uuid and `prev_state_change_message_uuid` to `None`. The first post-restart fetch returns the full transcript with `anchor_found: false`; the next real transition shifts the freshly-captured `last` into `prev` and the endpoint becomes useful.
- **Transcript rotation**: if Claude Code rewrites the transcript, the anchor uuid may disappear. → Endpoint reports `anchor_found: false` and returns an empty list; no crash.
- **Race between state flip and transcript flush**: a state change may be recorded before the transcript is flushed, making the "latest uuid at flip time" slightly stale. → Acceptable: the next fetch includes any messages whose uuid came after the anchor. Worst case is including one extra message from the previous window, which is preferable to missing one.

### Decision 6: Anchor selection accounts for uuid-less entries

Verified against real transcripts at `~/.claude/projects/*/*.jsonl`: entries of type `user`, `assistant`, `system`, `attachment` carry a `uuid`; entries of type `permission-mode` and `file-history-snapshot` do **not**. When capturing the anchor, walk back from end-of-file to the most recent entry that has a `uuid` and use that as the anchor. If no uuid-bearing entry exists in the file, the anchor is `None`.

This keeps "anchor = uuid" as a single universal rule. A null-anchor-dumps-everything fallback would be surprisingly noisy because uuid-less lines (snapshots, permission-mode) frequently land at the tail.

### Decision 7: `prev` anchor is exclusive

Response contains only lines *after* the `prev` anchor, not the anchor message itself. `prev` represents "end of the window before the most recent activity window"; including it would produce duplicates when clients poll repeatedly across state changes.

### Decision 8: Anchors advance only on real state transitions

Idempotent `/notify` or `/state-update` calls that don't change `current_state` must not advance either `prev` or `last`. Implementation: compare new state to old under the session mutex; only perform the `prev = last; last = new_uuid` shift when `current_state` actually differs from the prior value. This prevents idempotent hook calls from collapsing the response window.

### Decision 9: Include sidechain and uuid-less entries

The endpoint returns all raw JSONL entries between the `prev` anchor and end-of-file, including:
- entries with `isSidechain: true`
- entries that lack a `uuid` (e.g. `permission-mode`, `file-history-snapshot`)

Clients filter by type/role as needed. Keeping the server uniform avoids hidden filtering rules that would surprise callers.

### Decision 10: Concurrency via existing session mutex

Read and update the anchor under the existing session mutex (`Arc<Mutex<State>>` in `src/models.rs`). State mutations already serialize on this mutex; piggybacking keeps the anchor atomic with the `current_state` write — no new locking primitive needed.

### Decision 11: Missing transcript path returns an error

If the session has no `transcript_path`, respond with `404 Not Found` and a body like `{ "error": "session has no transcript_path" }`. The session exists but has no transcript to read, so there is no meaningful response to give; signaling that explicitly is more honest than a silent empty success. `404` is preferred over `409` to stay consistent with the "transcript missing/unreadable" case, which should likewise be an error rather than a silent empty success — see the corresponding spec scenario for the unreadable-transcript path.
