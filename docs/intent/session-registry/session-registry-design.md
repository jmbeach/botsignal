---
parent: high-level-design
prefix: REG
---

# Session Registry

## Context and Current State

This segment owns the registry itself: the `Session` record, the map it lives in, and the five endpoints that create, delete, read, pin, and navigate to entries — `POST /session-add`, `POST /session-remove`, `GET /status`, `POST /pin`, and `POST /navigate`. Everything else in the daemon is either a producer that mutates records the registry holds (hooks, the state poller, discovery, the reaper) or a consumer that reads them (`/events`, the activity-window endpoint). The registry is the vocabulary those parts share.

Storage is a `HashMap<String, Session>` keyed by `session_id`, inside `Arc<Mutex<State>>` (`src/models.rs`). Nothing is persisted; per the HLD's rebuild-don't-persist tenet, a daemon restart repopulates the map from process/pane discovery rather than from disk. The handlers live in `src/routes.rs`.

Registration is an upsert with enrichment: the request carries only `session_id`, `transcript_path`, `cwd`, `permission_mode`, `tmux_pane`, `terminal_app`, `pid`, and `source`, and the handler fills in everything else it can derive — permission mode from a pane reading when the body omits it, git branch from the cwd, tmux session and window names from the pane, initial state from a pane reading (else the transcript, else `active`), and the first state-change anchor from the transcript.

## The `Session` record

| Field | Type | Source | Wire policy |
|---|---|---|---|
| `session_id` | `String` | request / discovery | always present |
| `transcript_path` | `Option<String>` | request / discovery | emit null |
| `cwd` | `Option<String>` | request / discovery | emit null |
| `pid` | `Option<u32>` | request (CLI-resolved) / discovery | emit null |
| `permission_mode` | `Option<String>` | request body, else pane reading; kept current by the state poller (SESS-031) | emit null |
| `tmux_pane` | `Option<String>` | request / discovery | emit null |
| `terminal_app` | `Option<String>` | request body (CLI-resolved), else discovery | emit null |
| `current_state` | `Option<String>` | inference / hooks / poller (`SESS-*`) | emit null |
| `last_updated` | `Option<String>` | RFC3339; see below | emit null |
| `last_state_change_message_uuid` | `Option<String>` | transcript anchor (`SESS-001`) | emit null |
| `prev_state_change_message_uuid` | `Option<String>` | transcript anchor (`SESS-001`) | emit null |
| `pinned` | `bool` | `POST /pin`; at registration, kept from the session's own record or carried from the session it follows, else `false` | always present |
| `last_lines` | `Option<Vec<Value>>` | populated per-response in `/status` | omit when none |
| `branch` | `Option<String>` | `resolve_git_branch(cwd)` | omit when none |
| `tmux_session_name` | `Option<String>` | tmux pane resolution | omit when none |
| `tmux_window_name` | `Option<String>` | tmux pane resolution | omit when none |

There are two deliberate serde policies here, and the split is meaningful. The **context and enrichment** fields (`last_lines`, `branch`, `tmux_session_name`, `tmux_window_name`) carry `skip_serializing_if = "Option::is_none"`: they describe an environment the session may simply not have — no git repo, no tmux, no readable transcript — and their absence from the JSON says exactly that. The **identity and lifecycle** fields, including both state-change anchors, are always emitted, `null` included, so a consumer can key off their presence unconditionally; the anchors in particular are contractually always-present in `/status` because the activity-window client needs to distinguish "no anchor yet" from "field not in this build".

All wire names are the Rust field names verbatim — there is no `rename` or `rename_all` anywhere in the model. Every optional field is `#[serde(default)]`, so a partial JSON body deserializes without error; the endpoints rely on this rather than on per-endpoint request validation.

`pid` names the Claude process the session runs in. It is `null` when whoever created the record could not identify that process, and consumers must read `null` as "unknown", never as "not running". The registry stores the value as given and does not check that the process exists.

## Registration: `POST /session-add`

Request body (`SessionAddRequest`):

| Field | Type | Required | Meaning |
|---|---|---|---|
| `session_id` | `string` | yes | Registry key. |
| `transcript_path` | `string` | no | Path to the session's JSONL transcript. |
| `cwd` | `string` | no | Session working directory. |
| `permission_mode` | `string` | no | Permission mode reported by the hook. |
| `tmux_pane` | `string` | no | Pane ID (`%N`) the session runs in. |
| `terminal_app` | `string` | no | Terminal to activate, or the `"tmux"` sentinel. |
| `pid` | `number` | no | Process id of the Claude process the session runs in; a whole number from 0 to 4294967295. |
| `source` | `string` | no | How Claude Code says the session started: `startup`, `resume`, `clear`, or `compact`. Any other string is accepted and treated like an absent one. Used while registering, never stored on the record or shown to clients. |

The response is `200 OK` with an empty body, unconditionally — there is no failure mode short of a body that will not deserialize (which axum rejects with `422` before the handler runs), such as one whose `pid` is negative, fractional, too large, or not a number.

Registration first records the session as its pane's owner in `State` (SESS-028), then takes one pane reading for both state and permission mode, as discovery does (SESS-011); the rest of the enrichment happens before the lock is taken again. The pane reading and the tmux lookups run subprocesses, so registration waits on them with the pane already claimed; it runs as its own task that the request handler awaits, so a client that disconnects during that wait (a hook cancelled by Claude Code, or a CLI timeout) cannot leave the pane owned by a session that was never saved:

- **`permission_mode`** — the body value wins; when absent, it comes from a pane reading of the session's tmux pane (pane-reading segment), and stays null when there is no pane or the reading shows no mode. After registration the state poller keeps it current from the pane (session-state segment, SESS-031), and later hooks that report a mode set it too; the most recent wins.
- **`branch`** — `resolve_git_branch(cwd)`, which shells out to git; `None` outside a repo or when `cwd` is absent.
- **`tmux_session_name` / `tmux_window_name`** — resolved from `tmux_pane`; both `None` together when the pane is absent or unresolvable.
- **`current_state`** — from the pane reading when it is readable, else from transcript inference, else `active` (`SESS-003`), unless the registration keeps the record's value (`SESS-049`, *Registering a session again*).
- **`last_state_change_message_uuid`** — seeded from the transcript (`null` when it has no uuid or the read does not complete), with `prev_state_change_message_uuid` `null`, when the session has no record yet; otherwise both anchors keep the record's values (`SESS-001`).
- **`terminal_app`** — stored verbatim from the body. The CLI sets it to the literal `"tmux"` when the session has a pane, marking "focus this through tmux, not through a terminal window"; consumers that need a real application name (`/notify`, `/navigate`) filter that sentinel out and fall back to the daemon's configured default terminal.
- **`pid`** — stored verbatim from the body; `null` when the body omits it, including when an earlier registration of the same session had one.
- **`last_updated`** — current UTC, RFC3339.
- **`pinned`** — `true` when the session's own record is pinned (*Registering a session again*), or when it follows a pinned one in the same pane and process (*Keeping a pin through `/resume` and `/clear`*), else `false`.

The handler broadcasts `SessionAdded` whether or not the `session_id` was already registered.

In the same critical section the handler clears any stale-candidate record held for the `session_id`. That record is evidence about the process behind the previous registration, and says nothing about the one now registering.

### Registering a session again

Claude Code fires `SessionStart` again for a session id the registry already holds: after every compaction, and when a session is resumed under its own id. The new registration rebuilds the record from the request, as for a new session, except for fields that the request cannot supply because they record what happened since the first registration:

- **`pinned`** stays `true` if it was. A record that was not pinned can still take over a pin from the session it follows (*Keeping a pin through `/resume` and `/clear`*).
- **`last_state_change_message_uuid`** and **`prev_state_change_message_uuid`** keep their values, `null` included.
- **`current_state`** keeps its value only when a hook-driven request was handled while the registration was under way (`session-state` § Choosing a session's state source, *Hooks during a registration*). Otherwise it is set afresh.

This holds whatever the request's `source`, pane, pid or transcript path, because the session id alone says that it is the same conversation. The kept values are read from the record in the critical section that saves the new one, so a `/pin` or a state change handled while the registration was gathering its enrichment is not lost. If the record was removed in that time, there is nothing to keep and the session is saved as new.

Every other field is replaced, and one the request omits is cleared rather than kept: the hook's payload is the current truth about where the session runs. When that changes the session's pane, the same critical section updates which pane the session owns (`session-state` § Choosing a session's state source, *Changing panes*).

### Replacing the session a pane held before

`/resume` and `/clear` start a new session id inside the same Claude process. Claude Code fires `SessionEnd` for the old id, but it sometimes cancels that hook before it reaches the daemon, so the registry cannot count on `/session-remove` to drop the old session. Left alone, the old session stays listed until the Claude process exits, because the reaper finds that process running.

So when a session with a tmux pane is saved, the handler also removes every other session that names the same pane and is known to have ended. A session is known to have ended when either holds:

- the new session's `source` is `resume` or `clear`, both have the same `pid`, and the old session registered earlier: the process has moved on to the new session;
- its `pid` names no running process, by the same check pane ownership uses (SESS-028). Any running process counts, so a pid the OS has reused keeps the session until the reaper judges it.

The new session need not own the pane. A `claude -p` started from inside another session never owns the pane it inherits, yet its own id can change too.

An equal pid alone does not show that the old session ended. The reported pid is that of the topmost of an unbroken run of Claude processes (DISC-026), so a `claude -p` that another Claude starts with no shell in between, as from a hook, reports the outer session's pid as well as inheriting its pane. Its `source` is what tells it apart: a new Claude reports `startup`, while `/resume` and `/clear` report themselves. When `source` is missing or unfamiliar, the registry keeps the old session.

Two cases still remove a live session, because the reported values are the same as for a session that ended: a directly started `claude --resume` or `claude --continue` removes the outer session, and `/clear` or `/resume` in the outer session removes one it started directly that is still running.

Every other session on the pane stays. It may be that live outer session, and removing it would make its hooks fail with `404` and its notifications stop. When one of the two pids is unknown the registry cannot tell these cases apart, and it keeps the older session for the reaper to judge.

Each removal takes the same steps as `/session-remove` and the reaper, through one method on `State`: it deletes the record, clears the session's stale-candidate record and session-state's bookkeeping for it, broadcasts `SessionRemoved`, and reports the removal to notifications with the time it deleted the record, so that the session's pending notification is dismissed. The removals and the save share one critical section, with each `SessionRemoved` sent before the new session's `SessionAdded`, so no `/status` response shows both sessions. Each removal is logged at info level, naming both sessions and the pane.

A registration can also find itself overtaken. It gathers what it needs from the pane, git and the transcript before it saves; if a newer session with the same pane and `pid`, and a `source` of `resume` or `clear`, has been saved in that time, the older one has already ended, so the handler saves nothing and broadcasts nothing. When the newer one has arrived but is not saved yet, the older one is saved as usual and the newer one's save removes it. Whatever order the two finish in, the newer session is the one left. Newer means that its request arrived later: the daemon numbers registrations as they arrive, because pane ownership cannot tell two sessions apart when neither owns the pane.

### Keeping a pin through `/resume` and `/clear`

To the user, a pin marks the Claude running in a pane, and `/resume` and `/clear` keep that Claude running under a new session id. So the new session starts pinned when the session it follows was pinned. It follows a session when both have the same `tmux_pane` and the same known `pid`, and its own `source` is `resume` or `clear`. The pin is the only thing that carries over; the new session does not take the old one's state-change anchors, because they point into the old session's transcript.

The old session can leave by either route, and the pin survives both:

- **Its `SessionEnd` hook was cancelled.** The record is still there when the new session is saved, and the handler copies the pin as it removes the record.
- **Its `SessionEnd` hook arrived.** `/session-remove` deletes the record before the new session registers. When it deletes a pinned session that has a pane and a pid, it leaves a *held pin* on `State` for that pane and pid. The next registration with the same pane and pid, and a `source` of `resume` or `clear`, starts pinned and uses the held pin up. One with another `source` leaves it held.

A new Claude started later in the same pane has a different pid, so it starts unpinned: a registration that owns a pane and has a known pid discards that pane's held pins for other pids. One with no known pid leaves them, since it may be the same Claude. A held pin for a pane that is never used again stays in memory until the daemon restarts; it is one small entry and appears in no response. Reaping a session leaves no held pin, because its process has exited.

## Deregistration: `POST /session-remove`

Body is `{"session_id": "..."}`. The handler removes the key, clears any stale-candidate record for that `session_id`, holds the pin of a pinned session for the one that may follow it (*Keeping a pin through `/resume` and `/clear`*), and responds `200 OK`; a `SessionRemoved` broadcast is emitted only when a record was actually present, so removing an unknown session is a silent no-op on the event stream. The endpoint is deliberately idempotent — the `SessionEnd` hook can fire for a session the daemon never saw (started before the daemon, or already reaped), and the CLI reports any non-2xx status as a hook error (`CLI-028`), so a `404` would show the user an error they cannot act on.

Removal is not exclusive to this endpoint: registration removes ended sessions that held the new session's pane (*Replacing the session a pane held before*), and the reaper deletes sessions whose backing process is gone (reaper segment). All three go through the same removal method, so all three emit the same `SessionRemoved` event and report the removal to notifications the same way. A removal that finds no record reports nothing.

## Reading: `GET /status`

Response is `200 OK` with `{"claudes": [ <session>, … ]}` — an empty array when nothing is tracked, never `404`. Field-by-field, each element is the `Session` record above under its wire policy.

The handler clones every session, **drops the lock**, and only then reads transcripts to populate `last_lines` with the preview of recent messages (`transcripts` § The transcript readers). `last_lines` always comes from the transcript, even for a session whose state is read from its tmux pane; pane text never appears in it. This ordering is the point: transcript reads scale with session count and can block on cold cache or a slow filesystem, and `/status` is the most frequently polled endpoint in the system. Holding the session mutex across those reads would stall every hook request and both background loops.

Because `last_lines` is populated onto a clone, it is never stored in the map — its resting value is always `None` — and the event stream reads it again for each event it sends.

## Pinning: `POST /pin`

Body is `{"session_id": "...", "pinned": true|false}`. Known session: set the flag, respond `200 OK`, and broadcast `SessionUpdated` if the flag changed. Unknown session: `404 Not Found`. Setting the flag to its existing value is accepted and broadcasts nothing.

A pin toggle is announced like any other change to a session (`event-stream` § The event bus). It does not touch `last_updated`: pinning is a client-side annotation, not activity on the session.

## Navigation: `POST /navigate`

Body is `{"session_id": "..."}`. The route validates against the registry — `404 Not Found` for an unknown session, `422 Unprocessable Entity` for a session without a tmux pane — and otherwise hands the session's pane and effective terminal application (the session's own `terminal_app`, unless absent or the `"tmux"` sentinel, then the daemon default) to the platform's navigate-to-pane operation. The platform mechanics — window activation and pane focus per OS — belong to the platform segment; the `botsignal navigate` subcommand belongs to cli.

The response says what the platform reported:

| Platform result | Response |
|---|---|
| Success | `200 OK`, empty body |
| The platform cannot navigate at all, as on an unsupported OS | `501 Not Implemented`, body `{"error": "<reason>"}` |
| Any other error | `500 Internal Server Error`, body `{"error": "<reason>"}` |

`<reason>` is the text of the platform's error. Both failures are also logged at warn level. The two statuses differ because the remedies do: a `500` may succeed on another try, for example once a tmux client is attached, and a `501` never will on that daemon.

Navigation has two steps, activating the terminal and focusing the pane, and an error from either is a failure. A `500` can therefore arrive after the terminal has already come forward.

## `last_updated` semantics

The field means "when did the daemon last observe this session", not "when did its state last change". Four writers, two clocks:

| Writer | Value |
|---|---|
| `POST /session-add` | current UTC at handling |
| `POST /notify`, `POST /state-update` | current UTC at handling, including idempotent same-state calls (`SESS-010`) |
| State poller | the transcript file's modification time |
| Process discovery | the transcript file's modification time; `None` when it cannot be read |

Mixing wall-clock and file-mtime into one field is intentional and load-bearing: the poller compares each transcript's mtime against `last_updated` to decide whether re-inference is needed (`SESS-019`), which only works if poller-written values from the transcript are on the mtime clock. A state change the poller takes from a pane reading has no file time, and writing the transcript's mtime for it could move `last_updated` backwards past a hook's wall-clock write, so it writes the current time; that only makes the next fallback tick skip a transcript older than the change, which SESS-019's first-fallback rule already overrides. The cost is that `last_updated` is not a uniform clock across sessions, and a hook-driven update can push it ahead of any mtime and suppress the next poll cycle's re-inference for that session.

## Shared test builders

`tests/common/mod.rs` builds the two records this segment owns for any test that needs one. `session(id)` returns a `Session` with that id, `pinned` false, and every optional field `None`; `session_add_request(id)` returns a `SessionAddRequest` with that id and every optional field `None`. Tests override only the fields they care about, so a new field on either record is added to the tests in one place. Segments whose tests call these builders do not declare it under `## Relies on`.

## Relies on

- Registration's permission-mode fallback is the pane reading's status-bar mode (`pane-reading` § Permission mode from the status bar, PANE-020, PANE-021). Pinned by `registration_takes_permission_mode_from_the_body_then_the_pane` in `tests/pane_state_source_tests.rs`, which classifies a fixture capture.
- Deregistration leaves a pane the removed session owned without an owner (`session-state` § Choosing a session's state source, *One session per pane*, SESS-030). Pinned by `removing_the_owner_leaves_the_pane_without_one` in `tests/pane_state_source_tests.rs`.
- Registering a session from a different pane leaves the pane it was in without an owner (`session-state` § Choosing a session's state source, *Changing panes*, SESS-045). Pinned by `a_session_that_moves_leaves_its_old_pane_to_the_next_claude` in `tests/pane_state_source_tests.rs`.
- Registration checks whether an earlier session's process is running through the seam on `State` that pane ownership uses, and discards a pane's held pins only for a session that owns the pane (`session-state` § Choosing a session's state source, *One session per pane*, SESS-028). Pinned by `a_nested_session_does_not_replace_the_live_session_on_its_pane` in `tests/session_replacement_tests.rs`.
- Registering a session again keeps the anchor pair that its state changes left, and seeds the pair only for a session with no record (`session-state` § State-change anchors, SESS-001). Pinned by `a_session_registering_again_keeps_the_anchors_its_state_changes_left` in `tests/session_replacement_tests.rs`, which drives the transitions through `/state-update`.
- Registering a session again keeps the record's `current_state` when a hook-driven request was handled during the registration (`session-state` § Choosing a session's state source, *Hooks during a registration*, SESS-049). Pinned by `a_hook_handled_while_the_session_registers_again_keeps_its_state` in `tests/session_replacement_tests.rs`.
- A removal reports itself to notifications from inside the critical section that deletes the record, without waiting on the platform (`notifications` § When a session leaves the registry, NOTIF-035 to NOTIF-037). Pinned by the tests in `tests/removal_notification_tests.rs`, which remove sessions through `/session-remove`, a reaper sweep, and a replacement on the pane against a recording platform.
- Two session ids that ran in one Claude process report one pid, and so does a Claude started directly by that process, while one started from its shell reports its own (`discovery` § Process identity, DISC-026). Pinned by `a_resumed_session_replaces_the_one_its_process_ran_before` and `a_claude_started_directly_by_another_does_not_replace_it` in `tests/claude_ancestor_tests.rs`.
- `POST /navigate` tells a platform that cannot navigate from a navigation that failed by the kind of error the platform returns, and passes on that error's text (`platform` § The Platform trait and compile-time selection, PLAT-005, PLAT-012, PLAT-MAC-016). Pinned by `navigating_on_a_platform_that_cannot_answers_501_with_its_reason` in `tests/navigate_tests.rs`, which navigates on `NoopPlatform`.
- `last_lines` in `GET /status` is the transcript preview read, and is left out when that read reports a missing file (`transcripts` § The transcript readers, TRANS-001, TRANS-005, TRANS-019). Pinned by the tests in `tests/status_last_lines_tests.rs`.

## Segment boundaries

- **session-state** owns `current_state` and both anchors: the value set, the inference rules, the transition sources, and what registration seeds them to (`SESS-001`, `SESS-003`). This segment owns only their presence on the record and their wire policy.
- **discovery** owns how sessions found at startup are constructed and matched (`DISC-*`); they land in this registry through the same map, with `last_updated` on the mtime clock.
- **reaper** owns removal of sessions whose process has exited, and its grace period (`REAP-*`), including when a stale-candidate record is added; this segment holds the records on `State` and clears a session's on registration and removal.
- **transcripts** owns the JSONL reading utilities — the preview read behind `last_lines` and the last-uuid scan (`TRANS-*`). This segment owns where their results land.
- **event-stream** owns event types, which changes are announced, payload encoding, and delivery (`STREAM-*`); `SessionAdded`, `SessionRemoved`, and the `SessionUpdated` for a pin toggle are emitted from here.
- **cli** owns hook payload parsing, the client-side `terminal_app` resolution that produces the `"tmux"` sentinel, and sending the session's pid (`CLI-*`); this segment stores what it sends.
- **auth** owns the Bearer requirement in front of all five endpoints (`AUTH-*`).
- **platform** owns the navigate-to-pane mechanics behind `POST /navigate` (`PLAT-MAC-016`); this segment owns the route's contract (`REG-029` to `REG-031`, `REG-050`, `REG-051`).
- **activity-window** owns the endpoint that consumes `prev_state_change_message_uuid` (`MSGS-*`).

## Decisions & Alternatives

| Decision | Chosen | Alternatives Considered | Rationale |
|----------|--------|------------------------|-----------|
| Client disconnect during registration | Registration runs as a spawned task the handler awaits | Claim the pane only when saving the session | Claiming first keeps SESS-028's order, so the poller never reads the pane for its previous owner while the new session is being enriched; a spawned task finishes whether or not the handler is dropped, and costs one task per registration. |
| Registry storage | In-memory `HashMap` behind one mutex, rebuilt by discovery | SQLite; file-backed map | Per the HLD tenet, sessions are OS processes and persisted rows outlive them. Restart-and-rediscover is self-healing; nothing needs migration. |
| `session-add` on an existing id | Rebuild the record from the request, keeping only `pinned`, the anchor pair, and a `current_state` that a hook set during the registration | Overwrite the whole record; merge every non-null field into the existing record | The payload is authoritative for what it describes, so rebuilding guarantees that stale enrichment never survives. It says nothing about the pin or the anchors, and compaction re-fires the hook routinely, so overwriting them would discard the user's pin and the activity window mid-session. A full merge would need a rule per field for "omitted" versus "cleared", which the request shape cannot express. |
| Anchors when a session registers again with a different transcript path | Kept | Seed them again from the new transcript | The same session id is the same conversation, and a moved or copied transcript carries the same entry uuids. If the new file lacks the anchor, the activity window is empty with `anchor_found: false` until transitions replace it. |
| Reporting a failed navigation | An error status with the reason in the body | `200 OK` with a result field in the body; `200 OK` with the failure only logged | A client that checks only the status, as the CLI and the claude-garden dashboard do, would take any `200` for success. |
| A platform that cannot navigate | `501`, apart from the `500` for a failed attempt | `500` for both; refuse to register the route on such a platform | Retrying is pointless on an unsupported OS, and a client can tell that from the status without reading the reason. A missing route would answer `404`, which already means an unknown session. |
| Two serde policies on one struct | Omit context/enrichment fields; emit identity/lifecycle fields as null | One policy for all fields | Absence of `branch`/`tmux_*` is itself the information ("no repo", "no tmux"), while consumers of the anchors and `current_state` need those keys unconditionally to distinguish "not set" from "not supported". |
| `last_lines` populated per-response | Read transcripts after cloning and dropping the lock | Store `last_lines` on the record and refresh it on write | Keeps file I/O out of the critical section on the hottest endpoint, and keeps the stored record small — the tail would otherwise be duplicated in memory per session and go stale between reads. |
| `session-remove` for unknown ids | `200 OK` | `404` like `/pin` and `/state-update` | The `SessionEnd` hook legitimately fires for sessions the daemon never registered, and the CLI reports any non-2xx status as a hook error (`CLI-028`); a `404` would be noise no one can act on. |
| `pid` on the wire | Emitted, `null` when unknown | Internal-only field; omit when absent | It identifies the session's process, so it follows the identity-field policy, and a client can see whether a session is tied to a process or tracked by directory alone. |
| Stale-candidate record on re-registration | Cleared by `/session-add` and `/session-remove` | Leave clearing to the reaper's next sweep | A sweep that listed processes just before a session re-registered cannot see its new process; a surviving record would make that sweep delete a live session. |
| Session left on a pane by `/resume` or `/clear` | A new registration removes the others on its pane that are known to have ended | Rely on the `SessionEnd` hook; remove whichever session owned the pane before, whatever its pid; hide the old session but keep its record | Claude Code cancels some `SessionEnd` hooks, and the reaper cannot help while the shared process runs. Removing without evidence would delete a live session when a nested one with an unknown pid takes its pane, which costs that session its notifications; a leftover entry costs only a stale row. |
| Telling a continued session from a nested one with the same pid | The hook's `source`: only `resume` and `clear` continue a session | Pid and pane alone; also send the pid of the nearest Claude process and compare that | Pid and pane are the same for a Claude started directly by another, so relying on them deletes the live outer session and stops its notifications. The nearest pid would tell even a nested `--resume` apart, but only if every hook of a session runs under the same nearest Claude process, which nothing guarantees. |
| Scope of replacement | Sessions naming the same tmux pane | Any session with the same pid, tmux or not | The reported pid is that of the topmost of a run of Claude processes (DISC-026), so sessions that one Claude process launches directly all report the same pid while running at once. Outside tmux nothing else ties the two sessions together, and resuming one of them would remove its siblings. |
| Session whose transcript never appears | Not a sign that it ended | Remove it after N sweeps without a transcript file | A session waiting for its first prompt has no transcript either and can wait for hours, so no N separates the two. |
| Pin after `/resume` or `/clear` | Follows the pane and process, whether or not the `SessionEnd` hook arrived | Start every new session unpinned; copy the pin only when the old record is still there; key the pin by pane alone | The user pinned the Claude in that pane, which is still running. Copying only from a leftover record would make the pin survive or not depending on whether Claude Code cancelled a hook. Keyed by pane alone, a pin would pass to an unrelated Claude started there later. |
| Pin as a `Session` field | Boolean on the record, set by a dedicated endpoint | Separate pinned-ids set in `State` | [inferred] Every consumer that reads a session wants the flag with it; a side table would need joining in `/status`, `/events` snapshots, and every event payload. |
| `last_updated` clock | Wall clock for hook writes and pane-driven poller changes, transcript mtime for transcript-driven poller writes and discovery | Wall clock everywhere; transcript mtime for every poller write | The poller's mtime-vs-`last_updated` skip (`SESS-019`) is the mechanism that keeps polling cheap; it requires poller writes on the mtime clock. |

## Open Questions & Future Decisions

1. **Should `session-remove` align with `/pin` and `/state-update` on `404`?** Aligning would make the status codes predictable at the cost of the hook-fires-for-unknown-session case, where the CLI would report the `404` as a hook error (`CLI-028`).
2. **Should a leftover session outside tmux be removed too?** After `/resume` or `/clear` with a cancelled `SessionEnd` hook, a session with no pane stays listed until its Claude process exits. Matching on `source` and pid would cover it once a session's own process can be told apart from a Claude process that launched it.
3. **Should `last_lines` be a query-parameter opt-in on `/status`?** Every caller pays for N transcript preview reads whether or not it renders them.

## Technical Debt & Inconsistencies

- Two tmux resolvers exist across the registry's paths: `session_add` calls the concrete `tmux::resolve_tmux_context` directly while `/notify` goes through the injectable `state.tmux_resolver` on `State`. Only the latter is fakeable, so the enrichment on the registration path cannot be tested without a live tmux server — and `tmux_session_name`/`tmux_window_name` are consequently never exercised as populated values on that path.
- Status codes for unknown sessions are inconsistent across the registry: `session-remove` returns `200`, `pin` returns `404`.
- Pinning is invisible to the reaper: a pinned session whose process has exited is removed like any other, and nothing tests the interaction.
- `last_lines` is `#[serde(default)]`-deserializable despite never being read from the wire — it is a response-only field with a request-shaped declaration.
- All fields of `State` are public, so any module can mutate the session map directly; there are no invariant-preserving accessors, and nothing structurally prevents a writer from setting `current_state` to an unvalidated string.

## Behavioral Quirks

- **`terminal_app` holds a sentinel, not always an application.** The literal `"tmux"` means "route focus through tmux"; every consumer filters it before treating the value as an app name. A client rendering `terminal_app` verbatim will show `tmux` as the terminal.
- **`last_lines` never lives in the registry.** It is `None` in the map at all times and is populated onto a clone for the duration of a `/status` response, so a debugger or a direct-state test will never observe it set.
- **Pin does not refresh `last_updated`.** Pinning is the one registry mutation that leaves the timestamp alone.
- **`session-add` always returns `200`,** including for a `session_id` that is not a valid session, a `transcript_path` that does not exist, and a `tmux_pane` that no longer resolves. The registry accepts what the hook reports and enriches best-effort.
- **A discovered session's `last_updated` can be `null`** when its transcript mtime is unreadable, so consumers must not assume the field is set on every record in `/status`.

## References

- `session-registry-specs.md` — this segment's EARS specs (`REG-*`).
- `docs/intent/session-state/` — `current_state` and the anchor pair (`SESS-*`).
- `docs/intent/discovery/`, `docs/intent/reaper/` — the other two writers of the session map.
- `docs/intent/event-stream/` — the events this segment emits.
- `docs/high-level-design.md` — the rebuild-don't-persist tenet this registry implements.
- `tests/common/mod.rs` — the shared test builders.
- `src/models.rs` (`Session`, `State`, request/response types), `src/routes.rs` (`session_add`, `session_remove`, `status`, `pin`, `navigate`).
