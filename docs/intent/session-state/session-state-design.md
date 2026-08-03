---
parent: high-level-design
prefix: SESS
---

# Session State

## Context and Current State

This segment owns the answer to "what is each Claude Code session doing right now?" — the `current_state` value on every session, the rules that set it, and the transcript anchors that delimit each state transition. Two producers write state: hook-driven HTTP requests (`/notify`, `/state-update`) push transitions the moment Claude Code reports them, and the state poller pulls transitions out of transcript files for everything hooks miss (sessions started before the daemon, unwired hooks, interruptions). Per the HLD tenet, hooks are the fast path but never the only path — every state a hook can report must also be inferable from the transcript.

State values are `active`, `idle`, `waiting_for_user`, and `waiting_for_permission`. `current_state` is stored as `Option<String>` on the session; `None` is possible for sessions inserted without inference and renders as `"unknown"` in some outputs. There is no state enum in code — validation exists only on the `/state-update` path (`VALID_STATES` in `routes.rs`).

Implementation lives in `src/routes.rs` (hook-driven transitions, anchor rotation), `src/state_poller.rs` (the polling loop), and `src/process_discovery.rs::infer_session_state` (the inference rules — the function lives in the discovery module, but its *rules* are this segment's intent; the mechanical file-reading utilities it rides on belong to the transcripts segment).

## State transition sources

| Source | Trigger | Resulting state |
|---|---|---|
| `POST /session-add` | SessionStart hook | inferred from transcript; `active` when no transcript |
| `POST /notify`, `notification_type: "stop"` | Stop hook | `idle` |
| `POST /notify`, `notification_type: "permission_prompt"` | Notification hook | `waiting_for_permission` |
| `POST /notify`, any other / absent type | Notification hook, AskUserQuestion PreToolUse | `waiting_for_user` |
| `POST /state-update`, `state: "active"` | UserPromptSubmit / AskUserQuestion PostToolUse hooks (via `botsignal state-active`) | `active` |
| `POST /state-update`, other valid state | API clients | as given |
| State poller | transcript changed on disk | inferred from transcript |
| Startup discovery | daemon start | inferred from transcript |

`/state-update` rejects values outside the valid set with `400` and returns `404` for unknown sessions. `/notify` returns `404` for unknown sessions (the notification side of `/notify` belongs to the notifications segment; only its state effect is specified here).

## Transcript inference rules

`infer_session_state` reads the tail of the transcript JSONL (last 128 KB) and scans entries in reverse, returning a verdict from the first entry that yields one:

- **user entry** — skipped when `isMeta: true` or when its string content contains local-command markup (`<command-name>`, `<local-command-stdout>`, `<local-command-caveat>`). Content exactly `[Request interrupted by user]` (string form, or array content block with that text) → `idle`. Any other user message → `active`.
- **assistant entry** — by `stop_reason`: `end_turn` / `stop_sequence` → `idle`; `tool_use` → `waiting_for_user` if the content holds an `AskUserQuestion` tool use, else `waiting_for_permission`; absent/null (still streaming) → keep scanning backwards; any other value → `active`.
- **any other entry type** (`system`, `progress`, `file-history-snapshot`, …) — keep scanning.
- **fallback** — scan exhausted, file empty/missing/unreadable, or all lines malformed → `active`.

Reverse scanning makes the 128 KB tail-seek safe: a partial first line simply fails to parse and is skipped.

## The state poller

Every 5 seconds the poller runs a three-phase cycle designed to never hold the state mutex across file I/O:

1. **Collect** (lock held): snapshot `(session_id, transcript_path, current_state, last_updated)` for every session with a transcript path.
2. **Check** (lock released): `stat()` each transcript; skip the session when its mtime is not newer than `last_updated`; otherwise re-run inference, and — only when the inferred state differs — read the newest transcript uuid for the anchor shift.
3. **Apply** (lock re-acquired): re-compare `current_state` against the phase-1 snapshot and drop the update if a concurrent writer (e.g. `/notify`) already moved it; otherwise write the new state, shift the anchors, set `last_updated` to the transcript mtime, and emit a `SessionUpdated` broadcast.

## State-change anchors

Each session carries a lagging pair of transcript-uuid anchors, maintained by every code path that mutates `current_state`:

- `last_state_change_message_uuid` — the newest uuid-bearing transcript entry observed at the moment of the most recent transition.
- `prev_state_change_message_uuid` — the value `last` held before that transition.

On every real transition: `prev ← last; last ← newest transcript uuid` (or `null` when the transcript has no uuid-bearing entries), atomically with the state write. Idempotent same-state calls advance neither anchor. At registration/discovery, `last` is initialized from the transcript and `prev` starts `null`. Both fields always appear in `GET /status` (null allowed).

The lagging pair exists so that the activity-window segment's endpoint (`MSGS-*`) can return the messages of the *most recent activity window*: reading from `prev` includes the message that triggered the latest transition, which a single at-transition anchor would exclude. The `/notify` and `/state-update` handlers use a compare-and-retry pattern so the transcript read for the new anchor happens outside the mutex and is re-validated under it.

## Segment boundaries

- **session-registry** owns the `Session` data model, `last_updated` semantics, and registration/removal; this segment only specifies how registration seeds `current_state` and the anchors.
- **transcripts** owns the mechanical JSONL reading utilities (tail windows, last-uuid scan, permission-mode parse); this segment owns what the read content *means* for state.
- **websocket** owns broadcast event types and emission guarantees; this segment's transitions are among its triggers.
- **activity-window** consumes `prev_state_change_message_uuid`; the endpoint contract is specified there (`MSGS-*`).
- **reaper** removes dead sessions; staleness-to-`idle` (deferred below) is deliberately this segment's concern, not the reaper's — the reaper handles dead processes, staleness handles live-but-abandoned sessions.

## Decisions & Alternatives

| Decision | Chosen | Alternatives Considered | Rationale |
|----------|--------|------------------------|-----------|
| State source of truth | Dual: hooks push, poller pulls from transcripts | Hooks only; polling only | Hooks are instant but can be unwired or missed; the transcript is ground truth the poller can always converge on. Polling alone would add seconds of latency to every transition. |
| Anchor semantics | Lagging two-anchor pair; endpoint reads `prev` | Single anchor captured at transition | A single anchor excludes the message that *triggered* the transition — callers saw only post-transition entries (often just an `away_summary` line). Reading from the previous transition's anchor captures the whole activity window. |
| Poller locking | Three-phase collect/check/apply; no mutex across file I/O | Hold lock for the whole cycle | Transcript reads can be slow (large files, cold cache); holding the session mutex across them would stall every HTTP handler. The apply-phase re-check handles the resulting race. |
| Poller work-skip | Skip re-inference when transcript mtime ≤ `last_updated` | Re-infer every session every tick | [inferred] Most sessions are unchanged most ticks; the stat is cheap, inference + uuid scan are not. |
| Anchor capture point | Read the new anchor uuid lock-free in the check phase; re-validate state under the lock before applying | Read under the lock in apply | [inferred] Keeps the full-file uuid scan out of the critical section; the same-state re-check prevents redundant anchor shifts when a hook won the race. |
| Inference read strategy | 128 KB tail, reverse line scan, first verdict wins | Full-file parse; forward scan | [inferred] Transcripts grow to many MB; only the newest entries matter for state. Reverse scan tolerates the mid-line seek start. |
| `tool_use` mapping | Any pending non-AskUserQuestion `tool_use` → `waiting_for_permission` | Distinguish running-tool from permission-blocked | [inferred] The transcript alone cannot distinguish a tool that is executing from one blocked on approval; the pessimistic reading was chosen. A session merely running a long tool therefore shows `waiting_for_permission`. |
| Staleness detection home (deferred work) | State poller compares transcript mtime against a threshold | Teach `infer_session_state` about wall-clock time | Inference is a pure content function; time-based staleness is the poller's concern, and the poller already has the mtime. |
| Staleness clock (deferred work) | Transcript file mtime | JSONL entry `timestamp` fields | mtime is already available from the existing stat, reliably reflects the last write, and entry timestamps can be missing or malformed. |

## Open Questions & Future Decisions

### Deferred

1. **Staleness detection (`SESS-020`–`SESS-022`).** Sessions whose last meaningful entry is a user message infer `active` forever when the process dies mid-turn or the user walks away — the mtime skip means they are never re-evaluated, and inference has no concept of time. The deferred design: a per-cycle poller pass transitions `active` sessions to `idle` when the transcript mtime is older than `stale_session_timeout_secs` (settings.toml, default 300, 0 disables), regardless of the mtime skip. Only `active` sessions are affected. Queued as backlog item.
2. **Should a state enum replace stringly-typed states?** `None`, validated-only-on-one-path strings, and the `"unknown"` rendering are three symptoms of the same gap.
3. **Should idempotent hook calls broadcast?** Today a same-state `/notify` or `/state-update` still emits a `StateChanged` event and refreshes `last_updated` (see Behavioral Quirks); whether subscribers want that signal is undecided.

## Technical Debt & Inconsistencies

- The compare-and-retry anchor blocks in `notify` and `state_update` (`routes.rs`) are ~50 near-identical duplicated lines; the race re-check is also ABA-blind (a value changed away and back between snapshot and re-check is invisible).
- `read_last_message_uuid` scans the entire transcript on every real transition — the one full-file read on a hot path, in contrast to inference's 128 KB tail.
- Poller failures are silent: `stat()`/mtime errors and sessions vanishing between phases are swallowed with no logging, so a permanently unreadable transcript is invisible.
- When the apply-phase re-check drops an update, the computed mtime is also dropped, so `last_updated` stays behind and the next tick redoes the inference.
- `state_poller::testing` exports a legacy 3-tuple apply helper (hardcodes no anchor) beside the current 4-tuple one, and `check_transcripts_pub` discards the anchor it computed — the anchor path is not observable end-to-end through the test seams.
- The doc comment on `infer_session_state` claims a 16 KB tail; the code reads 128 KB.
- `session_add` overwrites an existing session wholesale, resetting both anchors (and the registry's `pinned` flag). A re-fired SessionStart hook silently discards the activity window.

## Behavioral Quirks

- **The anchor names read backwards.** Consumers wanting "messages since the last state change" must read `prev_state_change_message_uuid`, not `last_…` — `last` is the newest anchor and becomes `prev` on the next shift. The activity-window docs and specs are written accordingly.
- **`last_updated` means "last hook or poll touched me", not "last state change".** Idempotent same-state calls refresh it (and still broadcast a `StateChanged`), and the poller writes the transcript mtime rather than wall-clock now.
- **Two producers, two event types.** Hook-driven transitions broadcast `StateChanged`; poller-driven transitions broadcast `SessionUpdated` with the full session. A UI treating these as the same thing must handle both shapes.
- **Discovered sessions have no activity-window baseline** — `prev` starts `null` until the first observed transition, so the activity-window endpoint returns the full transcript for them.
- **`unknown` is a rendering, not a state.** `current_state: None` exists in the map (e.g. sessions inserted by tests or old discovery paths) and is rendered as `"unknown"` by `/pin`'s broadcast; nothing can set it via the API.

## References

- `session-state-specs.md` — this segment's EARS specs (`SESS-*`).
- `docs/intent/activity-window/` — the endpoint consuming the anchors (`MSGS-*`).
- `docs/high-level-design.md` — tenets; the three-mechanism approach this segment implements two-thirds of.
- `src/routes.rs`, `src/state_poller.rs`, `src/process_discovery.rs` (`infer_session_state`).
