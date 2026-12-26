---
parent: high-level-design
prefix: SESS
---

# Session State

## Context and Current State

This segment owns the answer to "what is each Claude Code session doing right now?" — the `current_state` value on every session, the rules that set it, and the transcript anchors that delimit each state transition. Two producers write state: hook-driven HTTP requests (`/notify`, `/state-update`) push transitions the moment Claude Code reports them, and the state poller reads each session for everything hooks miss (sessions started before the daemon, unwired hooks, interruptions, changes no hook reports). For a session with a tmux pane, the poller reads the pane, and the pane is the authority on current state (see [`docs/decisions/pane-output-drives-session-state.md`](../../decisions/pane-output-drives-session-state.md)). For a session without a readable pane, the poller falls back to transcript inference. Per the HLD tenet, hooks are the fast path but never the only path — every state a hook can report is also reachable by polling.

State values are `active`, `idle`, `waiting_for_user`, and `waiting_for_permission`. `current_state` is stored as `Option<String>` on the session; `None` is possible for sessions inserted without inference and renders as `"unknown"` in some outputs. There is no state enum in code — validation exists only on the `/state-update` path (`VALID_STATES` in `routes.rs`).

Implementation lives in `src/routes.rs` (hook-driven transitions, anchor rotation), `src/state_poller.rs` (the polling loop and source selection), and `src/process_discovery.rs::infer_session_state` (the transcript inference rules — the function lives in the discovery module, but its *rules* are this segment's intent; the mechanical file-reading utilities it rides on belong to the transcripts segment). What a pane shows, and which state that means, is the pane-reading segment's.

## State transition sources

| Source | Trigger | Resulting state |
|---|---|---|
| `POST /session-add` | SessionStart hook | the pane reading when the session has a readable pane; else inferred from transcript; `active` when neither |
| `POST /notify`, `notification_type` `"stop"`, `"idle_prompt"` or `"auth_success"` | Stop hook; Notification hook | `idle` |
| `POST /notify`, `notification_type: "permission_prompt"` | Notification hook | `waiting_for_permission` |
| `POST /notify`, any other / absent type | Notification hook, AskUserQuestion PreToolUse | `waiting_for_user` |
| `POST /state-update`, `state: "active"` | UserPromptSubmit / AskUserQuestion PostToolUse hooks (via `botsignal state-active`) | `active` |
| `POST /state-update`, other valid state | API clients | as given |
| State poller, pane source | every tick, for a session with a readable pane | the pane reading |
| State poller, transcript fallback | transcript changed on disk, for a session without a readable pane | inferred from transcript |
| Startup discovery | daemon start | the pane reading when readable; else inferred from transcript |

`idle_prompt` (Claude has waited a while for a new prompt) and `auth_success` (a login finished) are sent while the session sits at its prompt, which the pane reads as `idle`; mapping them to `idle` keeps a hook and the pane from disagreeing about the same screen.

When `/state-update` moves a session into `active` from any other state, the handler tells the notifications segment the session became active, with the moment it wrote the state, after releasing the state lock. A request that leaves the state unchanged reports nothing.

`/state-update` rejects values outside the valid set with `400` and returns `404` for unknown sessions. `/notify` returns `404` for unknown sessions (the notification side of `/notify` belongs to the notifications segment; only its state effect is specified here).

## Choosing a session's state source

Each tick, the poller picks one source per session:

1. **Pane.** When the session has a `tmux_pane` it owns (see *One session per pane*) and the pane-reading segment returns a reading with a state, that is the session's state. A reading the pane-reading segment reports as unrecognised (a screen that is not Claude Code's normal one) leaves the state as it was: the pane stays the source, and the daemon logs once that the session's screen is unrecognised, until a reading next reports a state.
2. **Transcript fallback.** When the session has no `tmux_pane`, does not own its pane, or its pane has been unreadable on 3 consecutive ticks, the state comes from transcript inference (below), gated by the transcript's modification time as before.

A single unreadable reading (one slow capture on a busy tmux server) does not move the session: for its first two unreadable ticks the session keeps its state and stays on the pane, and only the third falls back. That keeps one timeout from flipping a working session to whatever the transcript last implied and back again, which would shift the anchors twice and broadcast two false changes. A pane that becomes readable again takes over on the next tick. On the first fallback tick after the pane, inference runs even when the transcript is unchanged, so the session doesn't keep the pane's last state indefinitely. A session on the fallback with no transcript path keeps its state as it is. A session naming a pane that no session owns (its owner was removed) is logged once for that pane, so a session left on the fallback after its pane lost its owner is visible too. The daemon logs each switch from pane to transcript fallback, and back, naming the session and the reason, so a session quietly running on the weaker source is visible. A session that has no pane at all is logged once, the first time the poller evaluates it.

**One session per pane.** A pane shows one Claude Code process, so its readings apply to one session. This segment keeps a map from pane to its owning session: every registration or discovery that names a pane makes that session the pane's owner before its first pane reading is taken, replacing any earlier owner unless that owner's process is still running and the newcomer's process is known to be a different one (a Claude process started from inside the owner's session, which inherits its pane). Whether the owner's process is still running is checked by sending it signal 0, through a seam on `State` that tests replace. Startup readings for different sessions are taken concurrently, so a hung tmux server delays the listener by one capture timeout, not one per session. When several sessions found at one startup name the same pane, the most recently started process owns it, matching discovery's newest-first assignment. A session that names a pane it does not own takes the transcript fallback, and the daemon logs the conflict once for each pair of sessions. When the owner is removed, the pane has no owner until a session registers it again. This keeps a session left behind by `/resume` in the same pane from reading the new session's live state; removing such a session is the reaper's and registry's concern.

**Permission mode.** When a pane reading reports a permission mode that differs from the session's, the poller writes it to the session's `permission_mode`, with or without a state change and even during the hook grace window, which protects only the state. A reading with no mode (a dialog is open) leaves the mode alone. A change of mode alone does not touch `last_updated`, so the transcript fallback's mtime gate is unaffected. Hooks still set the mode when they report one, so the most recent of the two wins. The poller broadcasts one `SessionUpdated` per session per cycle, whatever changed.

**Hook grace window.** For 3 seconds after the daemon accepts a hook-driven request (`/notify`, `/state-update`) for a session, the poller does not apply a pane reading that disagrees with the session's state. A request that repeats the current state restarts the window too: it is the hook's latest word on the session. This covers the moment between a hook firing and the pane redrawing. During the window the poller leaves the session's state alone entirely: neither the pane nor transcript inference sets it. Only successfully handled requests start the window; a rejected one does not. After the window, the pane overrules whatever a hook set. A state an API client sets through `/state-update` is treated the same way: the pane is the authority on what a tmux session is doing, whoever wrote the last value.

## Transcript inference rules (fallback)

These rules decide state only for sessions without a readable pane. `infer_session_state` reads the tail of the transcript JSONL (last 128 KB) and scans entries in reverse, returning a verdict from the first entry that yields one:

- **user entry** — skipped when `isMeta: true` or when its string content contains local-command markup (`<command-name>`, `<local-command-stdout>`, `<local-command-caveat>`). Content exactly `[Request interrupted by user]` (string form, or array content block with that text) → `idle`. Any other user message → `active`.
- **assistant entry** — by `stop_reason`: `end_turn` / `stop_sequence` → `idle`; `tool_use` → `waiting_for_user` if the content holds an `AskUserQuestion` tool use, else `waiting_for_permission`; absent/null (still streaming) → keep scanning backwards; any other value → `active`.
- **any other entry type** (`system`, `progress`, `file-history-snapshot`, …) — keep scanning.
- **fallback** — scan exhausted, file empty/missing/unreadable, or all lines malformed → `active`.

Reverse scanning makes the 128 KB tail-seek safe: a partial first line simply fails to parse and is skipped.

## The state poller

Two seconds after its previous cycle finishes, the poller runs a four-phase cycle designed to never hold the state mutex across subprocess or file I/O:

1. **Collect** (lock held): snapshot `(session_id, tmux_pane, transcript_path, current_state, last_updated, time of last hook write)` for every session with a pane or a transcript path.
2. **Check** (lock released): for each session, take a pane reading when it owns a pane, with captures for different panes running concurrently so one hung capture costs the cycle at most its 1-second timeout; when it has none or the reading is unreadable, `stat()` the transcript, skip the session when its mtime is not newer than `last_updated`, and otherwise re-run inference. Only when the resulting state differs from the snapshot, and is not held back by the hook grace window, read the newest transcript uuid for the anchor shift.
3. **Apply** (lock re-acquired): drop a session's update if a `/session-add`, `/notify` or `/state-update` for it was accepted after the phase-1 snapshot, since the update was decided from a record that request has since replaced or overruled; otherwise write the new state, shift the anchors, set `last_updated`, and emit a `SessionUpdated` broadcast. Because a capture can hold phase 2 open for up to a second, the apply phase also re-checks, under the lock, the two facts the reading depended on: a hook-driven request handled since phase 1 starts the grace window and holds the state (SESS-025), and a pane reading is dropped if the session no longer owns the pane, for example because a `/session-add` during phase 2 claimed it (SESS-023).

4. **Report** (lock released): hand each pane-detected change applied in phase 3 to the notifications segment, which decides whether it notifies. A change counts as pane-detected when it was applied from a readable pane reading and, before this cycle, the state source the poller had recorded for the session was already the pane. That record is left by every cycle that reaches phase 3 for the session, including a cycle whose reading the hook grace window held back and an unreadable reading that keeps the session on the pane; an update dropped in phase 3 leaves the record and reports nothing, and the next cycle sees the same change again. A session added by `/session-add` or discovery takes its first state from a pane reading at that moment, so the poller's first cycle for it finds no recorded source. A change inferred from the transcript fallback is not reported. Neither is the first reading after a session moves to the pane, whether it is new to the poller (registered or discovered, already holding a state from its first pane reading) or coming back from the fallback: what that reading shows was not seen changing. A change into `active` is the exception: it is reported whether read from the pane or inferred from the transcript, whatever source came before, including on a session's first pane reading and the first after the fallback, because the notifications segment only dismisses on it, and a dismissal announces nothing a user could have missed. Each report carries the time the cycle's snapshot was taken, so a dismissal can spare a notification sent after it. Reporting runs after the lock is released, because deciding a notification asks tmux and the window server about focus.

The poller's own bookkeeping (pane owners, the time it last accepted a hook-driven request for each session, each session's run of unreadable readings, when a request last wrote each session's record, and which switches, conflicts, unowned panes and unrecognised screens it has already logged) lives in a session-state field of `State`, not on the `Session` record, so `/status` and the WebSocket payloads are unchanged.

The 2-second tick bounds how late a change no hook reports shows up. A pane capture is one short `tmux` subprocess per pane per tick; the transcript fallback stays mtime-gated, so the faster tick costs it only a `stat()`.

## State-change anchors

Each session carries a lagging pair of transcript-uuid anchors, maintained by every code path that mutates `current_state`:

- `last_state_change_message_uuid` — the newest uuid-bearing transcript entry observed at the moment of the most recent transition.
- `prev_state_change_message_uuid` — the value `last` held before that transition.

On every real transition, whichever source produced it: `prev ← last; last ← newest transcript uuid` (or `null` when the transcript has no uuid-bearing entries), atomically with the state write. Idempotent same-state calls advance neither anchor. When a session is first registered or discovered, `last` is initialized from the transcript and `prev` starts `null`. Registering a session that already has a record keeps both anchors as they are, `null` included, even when the state read at that moment differs from the recorded one: registration takes a fresh reading rather than observing a transition, so the difference does not shift them. Both fields always appear in `GET /status` (null allowed).

The lagging pair exists so that the activity-window segment's endpoint (`MSGS-*`) can return the messages of the *most recent activity window*: reading from `prev` includes the message that triggered the latest transition, which a single at-transition anchor would exclude. The `/notify` and `/state-update` handlers use a compare-and-retry pattern so the transcript read for the new anchor happens outside the mutex and is re-validated under it.

## Segment boundaries

- **session-registry** owns the `Session` data model, `last_updated` semantics, and registration/removal; this segment only specifies how registration seeds `current_state` and the anchors.
- **pane-reading** owns capturing a pane and classifying it into a state (`PANE-*`); this segment owns when readings are taken and how they combine with hooks and the transcript fallback.
- **transcripts** owns the mechanical JSONL reading utilities (tail windows, last-uuid scan); this segment owns what the read content *means* for state.
- **notifications** owns what a reported pane-detected change does: whether it notifies, with what content, and the already-showing check (`NOTIF-*`). This segment owns which changes are reported and when.
- **websocket** owns broadcast event types and emission guarantees; this segment's transitions are among its triggers.
- **activity-window** consumes `prev_state_change_message_uuid`; the endpoint contract is specified there (`MSGS-*`).
- **reaper** removes dead sessions; this segment never removes a session.

## Decisions & Alternatives

| Decision | Chosen | Alternatives Considered | Rationale |
|----------|--------|------------------------|-----------|
| State source of truth | Hooks push; the poller reads the pane, falling back to the transcript for sessions without a readable pane | Hooks plus transcript polling; pane only; hooks only | See [`docs/decisions/pane-output-drives-session-state.md`](../../decisions/pane-output-drives-session-state.md). Hooks are instant but can be unwired or missed; the pane shows Claude Code's own stable markers, while transcript inference breaks silently as the transcript's shape changes. Polling alone would add seconds of latency to every transition. |
| Hook vs pane | Pane overrules a hook-set state after a 3-second grace window | Pane overrules immediately; hook state sticks until the next hook | A hook can fire a moment before the pane redraws, and overruling at once would flip the state back for one tick. Letting hook state stick would let a missed or wrong hook outlive what the screen shows. |
| Two sessions naming one pane | The most recent registration or discovery owns the pane, unless the current owner's process is still running and the newcomer's process is known to be a different one; others take the transcript fallback | Read the pane for every session naming it; decide by pid alone; always let the newest registration win | Every session naming the pane would report the live session's state, so a leftover session looks alive. A nested `claude -p` started from a session's Bash tool inherits `TMUX_PANE` and registers on the same pane, but the screen is still the outer session's, so a live owner keeps the pane against a different process. `/resume` changes the session id inside the same process, so a newcomer with the owner's own process still takes over. A newcomer whose process is unknown takes over too, since registration order is always available while pids are not. |
| Unreadable pane | Keep the state for 2 unreadable ticks; fall back on the 3rd | Fall back at once; fall back only when the pane is gone | One capture over its timeout should not flip a working session; three ticks (about 6 seconds) still catch a pane that is really gone. |
| Permission mode source | Pane reading and hook both write it; latest wins | Hook only, pane as fallback when absent | A mode changed with shift+tab fires no hook, so a hook-only value goes stale for the rest of the session. |
| Fallback switches | Logged per switch, and once for a session with no pane | Silent | HLD tenet *degrade loudly, never silently*: a session on the weaker source should be visible as such. |
| Poller tick | 2 seconds | 5 seconds; 1 second | Pane-detected changes are the ones no hook reported, so the tick is their whole latency. One `tmux` call per pane every 2 seconds is cheap at tens of panes; 1 second doubles that for little gain when hooks cover the common transitions. |
| Anchor semantics | Lagging two-anchor pair; endpoint reads `prev` | Single anchor captured at transition | A single anchor excludes the message that *triggered* the transition — callers saw only post-transition entries (often just an `away_summary` line). Reading from the previous transition's anchor captures the whole activity window. |
| `idle_prompt` and `auth_success` | Map to `idle` | Map to `waiting_for_user` like other Notification hook types | Both arrive while the session sits at its prompt. Mapping them to `waiting_for_user` puts the state at odds with the pane, which overrules it three seconds later, so the state flips and a second notification follows. |
| Which poller changes notify | Only pane-detected changes whose previous cycle also read the pane | Every change the poller applies; pane changes including a session's first reading | The transcript fallback misreads in known ways, so its changes would announce events that did not happen. A first pane reading, at startup or after a fallback, would announce every idle session the moment the daemon starts or a pane comes back. |
| Poller locking | Collect, check and apply phases, then report; no mutex across file or subprocess I/O | Hold lock for the whole cycle | Transcript reads can be slow (large files, cold cache); holding the session mutex across them would stall every HTTP handler. The apply-phase re-check handles the resulting race. |
| Apply-phase drop rule | Drop a session's update when a request wrote its record after the snapshot | Drop only when the stored state already equals the new one; drop when `current_state` differs from the snapshot | Comparing states misses a request that re-registered the session with the same state (its fresh record would be overwritten by a reading taken before it), and misses a hook that moved the state away and back. A per-session record of the last accepted request catches every such write; a dropped update costs one tick. |
| Transcript fallback work-skip | Skip re-inference when transcript mtime ≤ `last_updated` | Re-infer every session every tick | [inferred] Most sessions are unchanged most ticks; the stat is cheap, inference + uuid scan are not. Pane readings have no equivalent cheap check, so they run every tick. |
| Anchor capture point | Read the new anchor uuid lock-free in the check phase; re-validate state under the lock before applying | Read under the lock in apply | [inferred] Keeps the full-file uuid scan out of the critical section; the same-state re-check prevents redundant anchor shifts when a hook won the race. |
| Anchors when a session registers again | Kept, whatever state the registration reads | Initialize them again; shift them when the state differs | Claude Code registers a session again after every compaction, and initializing would make the activity window the whole transcript. Shifting would move the window on every wrong reading, such as one taken while Claude Code is redrawing, and again when the state is corrected. With the anchors kept, a real change first seen at registration makes the window start earlier than that change, never later. A wrong reading still costs the one shift its correction makes (see Behavioral Quirks). |
| Inference read strategy | 128 KB tail, reverse line scan, first verdict wins | Full-file parse; forward scan | [inferred] Transcripts grow to many MB; only the newest entries matter for state. Reverse scan tolerates the mid-line seek start. |
| `tool_use` mapping | Any pending non-AskUserQuestion `tool_use` → `waiting_for_permission` | Distinguish running-tool from permission-blocked | [inferred] The transcript alone cannot distinguish a tool that is executing from one blocked on approval; the pessimistic reading was chosen. A session merely running a long tool therefore shows `waiting_for_permission`. |
| Transcript fallback's known misreadings | Kept as they are | Fix compaction, skill-command, oversized-attachment and stuck-active cases | The fallback serves only sessions without a readable pane, and each fix extends the list of transcript shapes the pane source exists to avoid. |

## Open Questions & Future Decisions

### Deferred

1. **Should a state enum replace stringly-typed states?** `None`, validated-only-on-one-path strings, and the `"unknown"` rendering are three symptoms of the same gap.
2. **Should idempotent hook calls broadcast?** Today a same-state `/notify` or `/state-update` still emits a `StateChanged` event and refreshes `last_updated` (see Behavioral Quirks); whether subscribers want that signal is undecided.

## Technical Debt & Inconsistencies

- The compare-and-retry anchor blocks in `notify` and `state_update` (`routes.rs`) are ~50 near-identical duplicated lines; the race re-check is also ABA-blind (a value changed away and back between snapshot and re-check is invisible).
- `read_last_message_uuid` scans the entire transcript on every real transition — one of two full-file reads on a hot path (the other is `read_last_lines` on every `GET /status`), in contrast to inference's 128 KB tail.
- Poller failures are silent: `stat()`/mtime errors and sessions vanishing between phases are swallowed with no logging, so a permanently unreadable transcript is invisible.
- When the apply-phase re-check drops an update, the computed mtime is also dropped, so `last_updated` stays behind and the next tick redoes the inference.
- The doc comment on `infer_session_state` claims a 16 KB tail; the code reads 128 KB.

## Behavioral Quirks

- **The anchor names read backwards.** Consumers wanting "messages since the last state change" must read `prev_state_change_message_uuid`, not `last_…` — `last` is the newest anchor and becomes `prev` on the next shift. The activity-window docs and specs are written accordingly.
- **`last_updated` means "last hook or poll touched me", not "last state change".** Idempotent same-state calls refresh it (and still broadcast a `StateChanged`), and the poller writes the transcript mtime for a change it took from the transcript, but the current time for one it took from the pane, which has no file time of its own and must not move `last_updated` backwards.
- **A pane-driven change can anchor one entry early.** The pane can show a change a moment before Claude Code writes the matching transcript entry: the spinner disappears just before the final assistant message lands. The anchor then records the entry before it, and the next activity window starts with the previous turn's final message. The overlap is one entry and is accepted rather than delaying anchors.
- **A wrong state read at registration still moves the activity window once.** Registering a session again keeps its anchors but sets `current_state` from a fresh reading (SESS-003), which can be wrong: a pane caught mid-redraw, or transcript inference taking a compaction summary for a user message when the pane gives no state. When the poller or a hook then corrects the state, that counts as a real transition and shifts the anchors. For a finished session read as `active`, the window then starts at the end of the finished turn and leaves that turn out until the next transition.
- **A fallback session can read `active` forever.** On the transcript fallback, a session whose last meaningful entry is a user message infers `active` until the transcript changes, including when the user walks away mid-turn. Sessions with a readable pane are not affected.
- **Two producers, two event types.** Hook-driven transitions broadcast `StateChanged`; poller-driven transitions broadcast `SessionUpdated` with the full session. A UI treating these as the same thing must handle both shapes.
- **Discovered sessions have no activity-window baseline** — `prev` starts `null` until the first observed transition, so the activity-window endpoint returns the full transcript for them.
- **`unknown` is a rendering, not a state.** `current_state: None` exists in the map (e.g. sessions inserted by tests or old discovery paths) and is rendered as `"unknown"` by `/pin`'s broadcast; nothing can set it via the API.

## Relies on

- Adding a field of its own to `State` (`platform` § The Platform trait and compile-time selection, PLAT-004), which keeps only platform working state out of `State`. Unpinned: PLAT-004 constrains what `State` holds, which no behavioral test can drive.
- Pane readings, the states they report, the unrecognised outcome and the unreadable case (`pane-reading` § Classification and § The reading, `PANE-*`). Pinned by `tests/pane_state_source_tests.rs`, which drives the poller, registration and discovery with pane-reading's own `PaneReading` values, including readings classified from fixture captures.
- An invalid pane id reads as unreadable without running tmux, and an unreadable reading carries its reason, which the source-change log names (`pane-reading` § Capturing a pane, PANE-003, PANE-005). Pinned by `an_empty_pane_id_does_not_read_whichever_pane_tmux_considers_current` in `tests/pane_state_source_tests.rs`, which uses the real `read_pane`.

## References

- `session-state-specs.md` — this segment's EARS specs (`SESS-*`).
- `docs/intent/activity-window/` — the endpoint consuming the anchors (`MSGS-*`).
- `docs/high-level-design.md` — tenets; the hook, pane and transcript mechanisms this segment combines.
- `docs/intent/pane-reading/` — pane capture and classification (`PANE-*`).
- `src/routes.rs`, `src/state_poller.rs`, `src/process_discovery.rs` (`infer_session_state`).
