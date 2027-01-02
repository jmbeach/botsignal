---
parent: high-level-design
prefix: NOTIF
---

# Notifications

## Context and Current State

This segment owns the policy layer of the desktop-notification path: the `POST /notify` contract, notifying on state changes the pane detects, how a notification is turned into the four things the platform layer needs to display something (title, subtitle, body, sound), and the rules that decide whether a notification is shown at all — deduplication (one pending notification per session), suppression (don't interrupt someone who is already looking at the pane), and, for pane-detected changes, skipping a notification Notification Center already shows.

`/notify` is the busiest hook-driven endpoint. Claude Code's `Notification` and `Stop` hooks, plus the `AskUserQuestion` `PreToolUse` hook, all arrive here through the `botsignal notify` CLI subcommand. Each request does two independent jobs: it produces a desktop notification, and it moves the session's `current_state`. The two are deliberately decoupled — a suppressed notification still changes state, and the state machinery is specified by the session-state segment, not here.

Notifications have two sources. The `/notify` handler in `src/routes.rs` serves hooks. The state poller hands this segment each change it reads from a session's pane, and `src/notify.rs` decides whether that change notifies. Both sources go through one dispatch routine in `src/notify.rs`, which resolves everything policy-level and then calls into the platform layer: `should_suppress_notification()`, then either `dismiss_notification()` (suppressed) or `send_notification()` (not suppressed). A pane-detected change that is not suppressed asks `has_pending_notification()` before sending. The registry reports each session it removes, and this segment dismisses that session's notification (*When a session leaves the registry*). Everything below those calls — how a notification is drawn, dismissed, replaced, or clicked, and how the platform knows what is still on screen — belongs to the platform segment.

The notification data model is platform-independent: `session_id`, `message`, `title`, and an optional `notification_type`. The request additionally carries an optional `tmux_pane`, which is presentation and routing context rather than part of the notification itself.

## The `/notify` contract

| Field | Required | Role |
|---|---|---|
| `session_id` | yes | Identifies the session; also the dedup key and the click-target lookup key |
| `message` | yes | Notification body |
| `title` | yes | Notification title |
| `notification_type` | no | Classification; drives sound selection and (via session-state) the state transition |
| `tmux_pane` | no | Pane to resolve a subtitle from, and the pane a click should focus |

A request missing any required field fails deserialization and returns `422` before the handler runs — nothing is dispatched and no state changes. A request naming an unknown session returns `404` at the top of the handler, again with no dispatch. Everything else returns `200` with a body of `{"subtitle": string|null}`.

`notification_type` is deliberately unconstrained. The types in circulation are `permission_prompt`, `idle_prompt`, `auth_success`, `elicitation_dialog`, and `stop` (synthesized by the CLI from `Stop` hook payloads), but an unrecognized value is accepted and delivered rather than rejected. New Claude Code hook events must not require a daemon upgrade to produce a notification; session-state's fallback mapping (unrecognized type → `waiting_for_user`) is the matching half of that decision.

## Notifying on pane-detected changes

The session-state segment's poller reports each state change it reads from a session's pane, and only those: a change inferred from the transcript fallback is never reported, and neither is a session's first pane reading (see `session-state` § The state poller). A change into `active` is reported whether the pane or the transcript fallback shows it, and whatever came before it, since this segment only dismisses on it. This segment decides which reported changes notify.

A reported change notifies when the session's new state is `idle`, `waiting_for_user` or `waiting_for_permission`. A change into `active` sends nothing; it dismisses the session's pending notification (see *Leaving a notifying state* below). A report reaches this segment after the poller has released the state lock, so a hook may have moved the session since; if the session is gone or no longer in the reported state, the report is dropped, since the hook's word is newer.

The decision runs in this order: suppression first, as for `/notify` (a suppressed change dismisses the session's pending notification and sends nothing); then the already-showing check; then dispatch.

**Already showing.** Before dispatching, the system asks the platform whether a pending notification for that session announces the same state. If one does, nothing is sent and nothing is dismissed: the one on screen already says what the pane now shows. This is what stops a pane reading from announcing an event a hook already announced, and stops a pane that shows the same state again after a brief change from re-announcing it. A pending notification for the same session in a different state is no reason to skip: the old one is dismissed and the new one sent, under the dedup rule. Each session therefore shows at most one notification, and it announces the session's current state.

**Content.** The poller has no hook payload, so the content comes from the state:

| New state | Title | Body | Sound looked up as `notification_type` |
|---|---|---|---|
| `idle` | `Claude finished` | `Waiting for your next prompt` | `stop` |
| `waiting_for_permission` | `Claude needs permission` | `Waiting for you to approve a tool` | `permission_prompt` |
| `waiting_for_user` | `Claude has a question` | `Waiting for your answer` | (no type) |

The `idle` title matches what the CLI sends for a `Stop` hook. The sound types are the ones the hooks reporting each state carry, so a per-type sound a user has configured applies to both sources. `waiting_for_user` is reported by hooks with several types, and by the `AskUserQuestion` hook with none, so it asks the settings resolver with no type, which gives the environment or configured default sound, not silence.

The subtitle is resolved from the session's own `tmux_pane`, as `/notify` does from the request's. The effective terminal app is resolved as for `/notify`. Suppression applies as for `/notify`, against the session's pane.

**Leaving a notifying state.** When a session becomes `active`, whether a `/state-update` hook moved it there, the pane shows it, or the transcript fallback infers it, the session's pending notification is dismissed. A hook that reports `active` for a session already `active` changes nothing and dismisses nothing. The user has answered, or Claude has started working again, so what it announced is over. Without this, a notification the user answered in the terminal would linger, and the next time the session reached the same state the already-showing check would find it and skip the new event. The cost is that a pane reading that briefly shows `active` dismisses a notification the next reading sends again. Suppression does not apply to a dismissal.

**A late dismissal spares newer notifications.** A dismissal on becoming `active` runs after the state lock is released, and `/notify` sends before it writes the session's new state (NOTIF-022), so a hook's notification can go out between the move into `active` and its dismissal. Each report therefore carries the time the move was observed (the poller cycle's snapshot, or the moment `/state-update` wrote the state), and the dismissal leaves alone any notification whose send began at or after that time: it announces something newer than the move being reported. A send that began before that time is dismissed even if it is still under way when the dismissal runs: the platform does not hand its notification to the OS if the send has not yet done so, and otherwise takes it down unless that would take down a newer send's.

**Hooks do not check.** A `/notify` request always dispatches, replacing whatever the session shows, because a hook carries the richer message (the question asked, the last thing Claude said). When a pane reading beats its hook, the hook's notification replaces the pane's.

## When a session leaves the registry

When the registry removes a session, whether `POST /session-remove` deleted it, the reaper found its process gone, or a new session registered on its pane replaced it, the session's pending notification is dismissed. A removed session has nothing left for a click to land on: its pane is closed, empty, or running a different session, so a notification left on screen would focus a pane that no longer belongs to any live session, or to the wrong one. Nothing is sent, and suppression does not apply.

The registry reports a removal only when it deleted a record, with the time it deleted it. A request to remove a session the registry does not hold reports nothing: no notification can be pending for it, since `/notify` rejects unknown sessions and a pane-detected change for one is dropped.

**The dismissal spares newer notifications.** Like a dismissal on becoming active, it leaves alone any notification whose send began at or after the removal. A session registered again under the same id may have sent it since, and that notification announces the new session's state. A send that began before the removal is dismissed even if it is still under way when the dismissal runs, as on becoming active. The cost is that a send that begins after the removal, for the session that was removed, keeps its notification (see Behavioral Quirks).

**The removal does not wait for it.** The registry removes sessions with its state lock held, and dismissing asks the platform, which on macOS runs a subprocess. The dismissal therefore runs on a thread of its own: the removal hands it off and returns at once, and no hook request or background loop waits on the platform for the lock. If the thread cannot be started, the dismissal is skipped with a line on stderr naming the session and the error, where `RUST_LOG` cannot hide it, and the removal goes through regardless: a notification left on screen costs one stray click, while a removal that failed would keep a dead session listed.

## Presentation resolution

Three values are resolved before anything reaches the platform. For `/notify` they come from the request and the session; for a pane-detected change, the session's `tmux_pane` stands in for the request's.

**Subtitle.** When the request carries a `tmux_pane`, the daemon resolves that pane's tmux session and window names on demand — one tmux call, not cached — and formats them as `"session [window]"`. When the window name comes back empty the subtitle is the session name alone, with no brackets. When there is no pane, tmux is not installed, or the pane no longer exists, there is no subtitle; the notification is still sent. The resolved subtitle (or `null`) is echoed in the response body, which is what makes tmux resolution observable to callers and testable without a display server.

**Effective terminal app.** The platform needs to know which application to activate when the notification is clicked. The session's own `terminal_app` is used, with one exception: the literal value `"tmux"` is a sentinel written at registration time to record "this session is inside tmux", not the name of an app that can be activated. When the session's value is that sentinel or absent, the daemon's configured default terminal is used instead.

**Sound.** The handler asks the settings segment for the sound that applies to this `notification_type` and passes the answer through to the platform. The resolution chain itself (per-type override, then `BOTSIGNAL_SOUND`, then the configured default, then nothing) is the settings segment's contract; this segment's intent is only that the lookup happens once per notification, is keyed by `notification_type`, and that a `None` answer is forwarded as "no sound specified" rather than being turned into a silent notification. `None` and `"none"` mean different things: `None` defers to platform default behaviour, `"none"` requests silence.

## Delivery policy

**Dedup.** At most one pending notification exists per `session_id` at any time. A new notification for a session replaces the session's outstanding one; notifications for other sessions are untouched. Three notifications arriving in quick succession for one session leave exactly one visible.

Each dispatched notification names the state it announces, and the platform keeps that with the pending notification so the already-showing check can ask for it. A pane-detected change announces its new state. A `/notify` request announces the state session-state maps its `notification_type` to (`stop`, `idle_prompt` and `auth_success` → `idle`, `permission_prompt` → `waiting_for_permission`, anything else → `waiting_for_user`).

This segment does not implement dedup. It issues at most one `send_notification()` per notification and keeps no pending list; each platform implementation enforces the invariant with whatever its notification system offers (a notification group that supports removal, an in-place ID replacement, a queue keyed by session). Keeping the policy here and the mechanism there is what lets a platform choose *how* replacement works without changing what the user experiences.

**Suppression.** A notification is not delivered when the user is demonstrably already looking at the session that produced it. The check runs before dispatch and takes two shapes:

- **Session in a tmux pane** — suppress when the source pane is fully focused (its tmux session is attached, its window is the active window, and it is the active pane in that window) *and* the terminal application is the frontmost application.
- **Session not in tmux** — suppress when the terminal application is frontmost *and* it has exactly one window. With one window there is nowhere else the session could be; with more than one, the visible window may belong to a different session, so the notification is sent.

Every input to this decision fails toward notifying. If tmux cannot be queried, if the terminal app cannot be located, or if the window count cannot be determined, the answer is "do not suppress". A missed notification is a worse failure than a redundant one.

Suppression affects delivery only. The response is still `200` with the resolved subtitle, and the session's state transition still happens — a `stop` notification suppressed because you were watching the pane still moves the session to `idle`. Each suppression is logged at info level, because a notification that never appears is otherwise indistinguishable from one that was never requested.

A suppressed notification still clears what came before it: the session's pending notification is dismissed, and nothing new is added. Otherwise a notification from a moment ago would outlive the event that superseded it, which the dedup rule forbids. This goes through the platform's dismiss call, separate from the send call that suppression skips.

The same suppression question is asked a second time when a notification is clicked, against a fresh snapshot of focus state: if the user has already navigated to the pane in the interval, the click performs no focus actions. Send-time and click-time answers can legitimately differ, and that is the point — the world moves between the two moments.

## Segment boundaries

- **session-state** owns the `notification_type` → `current_state` mapping and the anchor bookkeeping that rides along with it (`SESS-005`–`SESS-007`, `SESS-001`); this segment specifies only that dispatch precedes it and is independent of it. It also owns which state changes count as pane-detected and when they are reported; this segment owns what a reported change does.
- **platform** owns delivery mechanics: how a notification is drawn, how dedup replacement and dismissal are implemented, how it knows which notifications are still pending, how each OS answers the focus and frontmost questions, click handling, and how a sound string is interpreted (`PLAT-*`).
- **settings** owns the sound configuration schema and the per-type/env/default resolver (`CFG-*`); this segment owns that dispatch consults it and forwards the result.
- **cli** owns payload normalization upstream of the request — synthesizing the `stop` type and title from `Stop` hook payloads, formatting `AskUserQuestion` prompts, truncation, and attaching the pane ID (`CLI-*`).
- **session-registry** owns the `terminal_app` field and the `"tmux"` sentinel written at registration; this segment owns how that value is interpreted at dispatch. It also owns when a session is removed and reports each removal; this segment owns what a removal does to the session's notification.
- **event-stream** owns broadcast events; state changes triggered by `/notify` surface there.

## Decisions & Alternatives

| Decision | Chosen | Alternatives Considered | Rationale |
|----------|--------|------------------------|-----------|
| Unknown `notification_type` handling | Accept and deliver | Reject with `400`; drop silently | Claude Code adds hook events over time; rejecting unknown types would make a daemon upgrade a prerequisite for new events, and dropping silently would lose the notification entirely. |
| Dedup ownership | Platform implementations, behind `send_notification()` | Pending list in the handler | The natural mechanism differs per OS (group removal vs. ID reuse); a handler-level list would have to duplicate and second-guess platform state that the OS already owns. |
| Suppression evaluated in the handler | Handler asks the platform a yes/no question, then decides | Platform decides internally inside `send_notification()` | Keeps the policy — and the info-level log, and the fact that state still changes — visible at the level that owns the endpoint, while the OS-specific evidence gathering stays in the platform. |
| Suppression failure direction | Fail open (notify) on every unresolvable input | Fail closed; treat unknown as focused | [inferred] A false notification costs an interruption; a missing one costs the whole feature. Every branch that cannot determine focus returns "not focused". |
| Non-tmux suppression rule | Frontmost terminal with exactly one window | Track which window holds which session | [inferred] Without tmux there is no pane identity to compare against; window count is the only available proxy, and one window is the only case where the answer is unambiguous. |
| Suppression re-check at click time | Re-evaluate against a fresh focus snapshot; skip focus actions when already there | Trust the send-time decision | Time passes between display and click. Re-checking avoids a jarring window raise and synthetic focus sequence when the user is already on the pane. |
| Subtitle resolved on demand per request | One tmux call at notify time | Cache tmux context on the session; read stored `tmux_session_name`/`tmux_window_name` | Panes get renamed and moved between windows; stored context goes stale, and the subtitle's only job is to tell the user *where* the notification came from. |
| Sound resolved before dispatch, not in the platform | Handler resolves via settings, passes a string | Platform reads settings itself | Keeps settings a single-consumer concern of the policy layer and keeps platform implementations pure functions of their arguments — which is what makes them testable with recording doubles. |
| Subtitle echoed in the response | `{"subtitle": …}` | Empty `200` body | Makes tmux resolution assertable end-to-end without a notification backend, and gives the CLI a way to confirm context was found. |
| Pane-detected changes notify | Into `idle` and both waiting states, unless a pending notification announces the same state | Only hooks notify; notify on every pane-detected change | A session whose hooks missed an event, or are not wired up, still gets a notification. Notifying on every change would announce each hook-reported event twice and re-announce a state the pane loses for one reading. |
| Already-showing check, hooks vs. pane | Only pane-detected changes check; `/notify` always replaces | Both check | A hook's message is richer than the pane's generic text; the rare double banner when a pane reading beats its hook costs less than losing the hook's content. |
| What "already showing" asks | The platform's pending notifications, by session and announced state | A record in this segment of what was sent | The platform already tracks which notifications are still on screen and drops them when clicked or closed. A separate record would go stale the moment the user dismisses one. After a daemon restart the platform tracks nothing, so one duplicate can follow; that fits rebuilding state rather than persisting it. |
| Pane-detected content | Fixed title, body and sound type per state | Text read from the pane; the session's last transcript lines | The pane reading classifies a screen and extracts no text, and transcript lines are what the fallback misreads. A fixed line per state is always right, if plain. |
| Becoming active | Dismiss the session's pending notification | Leave it until replaced or answered | A notification left over from an answered event would make the already-showing check skip the next event in the same state. A brief misreading as `active` costs one re-sent notification. |
| Suppression and pending notifications | A suppressed notification dismisses the session's pending one | Leave it in place | Leaving it breaks the one-pending-per-session rule: an older notification outlives the event that replaced it. |
| A removed session's notification | Dismissed on removal, on a thread of its own, sparing sends that began at or after the removal | Leave it until clicked or replaced; dismiss with the state lock held; have each caller dismiss after releasing the lock | A notification left for a removed session focuses a dead pane, or another session's, when clicked. Dismissing under the lock would run a platform subprocess inside the session mutex. Leaving it to the callers would put the duty on every removal path, and a path that forgot it would leave the notification behind; handing it off from the one removal method covers every path. |
| Notification dispatched before state update | Dispatch first, then transition | Transition first, then dispatch | [inferred] The notification is the user-visible, time-sensitive half; the state write involves a transcript read for the anchor and can retry. See Behavioral Quirks for the consequence. |

## Open Questions & Future Decisions

1. **Should `notification_type` become a closed enum with an `Other(String)` arm?** Today it is an `Option<String>` compared against literals in two places (sound lookup here, state mapping in session-state), with no shared list of known values. Forward-compatibility does not require the type to be unstructured.
2. **Should suppression be user-configurable?** There is no setting to disable it. A user on a large monitor who keeps the terminal frontmost while working elsewhere gets no notifications at all, with only an info log to explain it.
3. **Should the two-window case suppress?** The single-window rule is deliberately blunt. Per-window session attribution would be more accurate but needs window-to-session mapping that nothing currently maintains.

## Technical Debt & Inconsistencies

- `get_sound_for_type` re-reads and re-parses `settings.toml` on every notification — a disk read and a TOML parse per request, with no caching.
- The `"tmux"` sentinel filter is duplicated verbatim in the `/notify` and `/navigate` handlers; the same string carries two unrelated meanings (a real terminal app name vs. "runs under tmux").
- `/notify` uses the injectable `tmux_resolver` from state while `/session-add` calls the concrete tmux function directly, so tmux resolution is fakeable on only one of the two paths.
- The route-level dedup tests (`notify_dedup_tests`, `notify_dedup_isolation_tests`) assert the opposite of their names: they pin that the route dispatches once per request and does *not* dedup. The real dedup invariant is untested at any level.
- Suppression tests exercise test doubles (`NoopPlatform` never suppresses, `SuppressingPlatform` always does), verifying the doubles rather than the decision rules. Only the macOS pure decision function has direct unit coverage.
- A notification whose delivery fails inside the platform is lost with no error surfaced to the caller — the response is `200` either way.

## Behavioral Quirks

- **The notification fires before the session is re-checked.** Dispatch happens before the state-transition loop, which re-reads the session. A session removed mid-request still produces a desktop notification, then the state loop finds nothing and exits. When that send begins after the removal, the removal's dismissal spares it, since it cannot be told from a send for a session registered again under the same id, and the notification stays until it is clicked, closed, or replaced. A send that began before the removal is taken down by the dismissal, even when it posts after the dismissal has run. A pane-detected change has the same window: it checks the session, releases the lock to resolve the subtitle, and then dispatches.
- **Suppressed does not mean unhandled.** A suppressed notification still returns `200`, still resolves and returns a subtitle, and still moves the session's state. Only the delivery is skipped.
- **`404` and `422` mean different things about ordering.** `422` is a deserialization failure — the handler never ran and the session was never looked up. `404` means the body was well-formed but the session is unknown. A malformed body for an unknown session reports `422`.
- **Sound `None` and sound `"none"` are not the same.** `None` means "say nothing about sound" and lets the platform's default behaviour apply; `"none"` is an explicit request for silence.
- **The click-time focus check can disagree with the send-time one.** Both are correct for their moment; a notification that was worth sending can be worth not acting on by the time it is clicked.
- **A subtitle is not evidence the pane still exists.** It is resolved at send time from the pane ID in the request; by click time the pane may be gone, and focusing it will simply fail.

## Relies on

- Delivery, replacement of a session's outstanding notification, and the answer to whether the user is already looking at the session all come from the platform trait and its implementation (`platform` § The Platform trait and compile-time selection, § macOS implementation, PLAT-001, PLAT-MAC-001, PLAT-MAC-017 to PLAT-MAC-023). Unpinned: the route tests substitute a fake platform.
- The sound for a notification type is the one the settings resolver returns (`settings` § Precedence resolvers, CFG-017 to CFG-021). Pinned by the tests in `tests/notify_sound_tests.rs`.
- The terminal app defaults to the configured one (`settings` § Precedence resolvers, CFG-014). Unpinned.
- The `"tmux"` sentinel is recognised in the session's recorded terminal app (`session-registry` § Registration: `POST /session-add`, REG-010). Unpinned: `notify_filters_tmux_terminal_app_to_default` in `tests/click_focus_tests.rs` writes the sentinel itself instead of registering a session.
- A suppressed notification still applies the state that its type maps to (`session-state` § State transition sources, SESS-005 to SESS-007). Pinned for `stop` by `notify_suppresses_send_but_still_updates_state_when_pane_is_focused` in `tests/suppress_notify_integration_tests.rs`.
- A `/notify` notification announces the state its `notification_type` moves the session to (`session-state` § State transition sources, SESS-005, SESS-006, SESS-007). Pinned by `a_notify_announces_the_state_its_type_moves_the_session_to` in `tests/pane_notification_tests.rs`, which compares the announced state with the state the request leaves the session in.
- Pane-detected changes arrive only from pane readings, never the transcript fallback or a session's first reading (`session-state` § The state poller, SESS-040, SESS-041), and a move into `active` arrives from the pane whatever source came before it, or from the transcript fallback, with the time of the cycle's snapshot (SESS-044). Pinned by `a_change_read_from_the_pane_after_a_pane_cycle_is_reported`, `a_change_into_active_read_from_the_pane_is_reported` and `the_first_pane_reading_after_the_fallback_reports_a_move_into_active` in `tests/pane_notification_tests.rs`, which drive the poller.
- A hook that moves a session into `active` is reported, with the time it wrote the state (`session-state` § State transition sources, SESS-042). Pinned by `a_state_update_into_active_reports_the_session_became_active` in `tests/pane_notification_tests.rs`.
- Pending notifications can be dismissed and asked about by session and announced state, and a late dismissal spares a notification whose send began at or after the time it is given and covers one whose send began earlier, even while that send is under way (`platform` § The Platform trait and compile-time selection, § macOS implementation, PLAT-001, PLAT-MAC-028, PLAT-MAC-029, PLAT-MAC-033, PLAT-MAC-034, PLAT-MAC-035). Pinned by the recording platform in `tests/pane_notification_tests.rs`, which keeps a pending notification per session as the trait contract states it (a send replaces, a dismiss clears). Covering a send under way is unpinned here: the recording platform completes each send before returning, so no send is under way when a dismissal runs.
- Every removal of a registered session, by `/session-remove`, the reaper, or a replacement on its pane, is reported with the time the record was deleted, from the one removal method all three use (`session-registry` § Replacing the session a pane held before, § Deregistration: `POST /session-remove`, REG-049). Pinned by the tests in `tests/removal_notification_tests.rs`, which remove sessions by each of the three paths.

## References

- `notifications-specs.md` — this segment's EARS specs (`NOTIF-*`).
- `docs/intent/platform/` — delivery mechanics, dedup implementation, per-OS focus detection, click handling (`PLAT-*`).
- `docs/intent/settings/` — sound configuration schema and resolution chain (`CFG-*`).
- `docs/intent/session-state/` — the `notification_type` → state mapping (`SESS-005`–`SESS-007`).
- `docs/high-level-design.md` — tenets; the notification half of the "hooks are the fast path" mechanism.
- `src/routes.rs` (`notify`), `src/notify.rs` (dispatch, pane-detected changes, and removals), `src/platform/mod.rs` (`Platform::send_notification`, `should_suppress_notification`), `src/tmux.rs` (`resolve_tmux_context`, `is_pane_focused`), `src/settings.rs` (`get_sound_for_type`).
