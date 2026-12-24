---
parent: high-level-design
prefix: NOTIF
---

# Notifications

## Context and Current State

This segment owns the policy layer of the desktop-notification path: the `POST /notify` contract, how a raw notification request is turned into the four things the platform layer needs to display something (title, subtitle, body, sound), and the two rules that decide whether a notification is shown at all — deduplication (one pending notification per session) and suppression (don't interrupt someone who is already looking at the pane).

`/notify` is the busiest hook-driven endpoint. Claude Code's `Notification` and `Stop` hooks, plus the `AskUserQuestion` `PreToolUse` hook, all arrive here through the `botsignal notify` CLI subcommand. Each request does two independent jobs: it produces a desktop notification, and it moves the session's `current_state`. The two are deliberately decoupled — a suppressed notification still changes state, and the state machinery is specified by the session-state segment, not here.

The handler lives in `src/routes.rs` (`notify`). It resolves everything policy-level itself and then makes exactly two calls into the platform layer: `should_suppress_notification()` and, unless suppressed, `send_notification()`. Everything below those two calls — how a notification is drawn, dismissed, replaced, or clicked — belongs to the platform segment.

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

## Presentation resolution

Three values are resolved in the handler before anything reaches the platform.

**Subtitle.** When the request carries a `tmux_pane`, the daemon resolves that pane's tmux session and window names on demand — one tmux call, not cached — and formats them as `"session [window]"`. When the window name comes back empty the subtitle is the session name alone, with no brackets. When there is no pane, tmux is not installed, or the pane no longer exists, there is no subtitle; the notification is still sent. The resolved subtitle (or `null`) is echoed in the response body, which is what makes tmux resolution observable to callers and testable without a display server.

**Effective terminal app.** The platform needs to know which application to activate when the notification is clicked. The session's own `terminal_app` is used, with one exception: the literal value `"tmux"` is a sentinel written at registration time to record "this session is inside tmux", not the name of an app that can be activated. When the session's value is that sentinel or absent, the daemon's configured default terminal is used instead.

**Sound.** The handler asks the settings segment for the sound that applies to this `notification_type` and passes the answer through to the platform. The resolution chain itself (per-type override, then `BOTSIGNAL_SOUND`, then the configured default, then nothing) is the settings segment's contract; this segment's intent is only that the lookup happens once per notification, is keyed by `notification_type`, and that a `None` answer is forwarded as "no sound specified" rather than being turned into a silent notification. `None` and `"none"` mean different things: `None` defers to platform default behaviour, `"none"` requests silence.

## Delivery policy

**Dedup.** At most one pending notification exists per `session_id` at any time. A new notification for a session replaces the session's outstanding one; notifications for other sessions are untouched. Three notifications arriving in quick succession for one session leave exactly one visible.

The handler does not implement this. It issues exactly one `send_notification()` per request and keeps no pending list; each platform implementation enforces the invariant with whatever its notification system offers (a notification group that supports removal, an in-place ID replacement, a queue keyed by session). Keeping the policy here and the mechanism there is what lets a platform choose *how* replacement works without changing what the user experiences.

**Suppression.** A notification is not delivered when the user is demonstrably already looking at the session that produced it. The check runs before dispatch and takes two shapes:

- **Session in a tmux pane** — suppress when the source pane is fully focused (its tmux session is attached, its window is the active window, and it is the active pane in that window) *and* the terminal application is the frontmost application.
- **Session not in tmux** — suppress when the terminal application is frontmost *and* it has exactly one window. With one window there is nowhere else the session could be; with more than one, the visible window may belong to a different session, so the notification is sent.

Every input to this decision fails toward notifying. If tmux cannot be queried, if the terminal app cannot be located, or if the window count cannot be determined, the answer is "do not suppress". A missed notification is a worse failure than a redundant one.

Suppression affects delivery only. The response is still `200` with the resolved subtitle, and the session's state transition still happens — a `stop` notification suppressed because you were watching the pane still moves the session to `idle`. Each suppression is logged at info level, because a notification that never appears is otherwise indistinguishable from one that was never requested.

The same suppression question is asked a second time when a notification is clicked, against a fresh snapshot of focus state: if the user has already navigated to the pane in the interval, the click performs no focus actions. Send-time and click-time answers can legitimately differ, and that is the point — the world moves between the two moments.

## Segment boundaries

- **session-state** owns the `notification_type` → `current_state` mapping and the anchor bookkeeping that rides along with it (`SESS-005`–`SESS-007`, `SESS-001`); this segment specifies only that dispatch precedes it and is independent of it.
- **platform** owns delivery mechanics: how a notification is drawn, how dedup replacement is implemented, how each OS answers the focus and frontmost questions, click handling, and how a sound string is interpreted (`PLAT-*`).
- **settings** owns the sound configuration schema and the per-type/env/default resolver (`CFG-*`); this segment owns that dispatch consults it and forwards the result.
- **cli** owns payload normalization upstream of the request — synthesizing the `stop` type and title from `Stop` hook payloads, formatting `AskUserQuestion` prompts, truncation, and attaching the pane ID (`CLI-*`).
- **session-registry** owns the `terminal_app` field and the `"tmux"` sentinel written at registration; this segment owns how that value is interpreted at dispatch.
- **websocket** owns broadcast events; state changes triggered by `/notify` surface there.

## Relies on

- Delivery, replacement of a session's outstanding notification, and the answer to whether the user is already looking at the session all come from the platform trait and its implementation (`platform` § The Platform trait and compile-time selection, § macOS implementation, PLAT-001, PLAT-MAC-001, PLAT-MAC-017 to PLAT-MAC-023). Unpinned: the route tests substitute a fake platform.
- The sound for a notification type is the one the settings resolver returns (`settings` § Precedence resolvers, CFG-017 to CFG-021). Pinned by the tests in `tests/notify_sound_tests.rs`.
- The terminal app defaults to the configured one (`settings` § Precedence resolvers, CFG-014). Unpinned.
- The `"tmux"` sentinel is recognised in the session's recorded terminal app (`session-registry` § Registration: `POST /session-add`, REG-010). Unpinned: `notify_filters_tmux_terminal_app_to_default` in `tests/click_focus_tests.rs` writes the sentinel itself instead of registering a session.
- A suppressed notification still applies the state that its type maps to (`session-state` § State transition sources, SESS-005 to SESS-007). Pinned for `stop` by `notify_suppresses_send_but_still_updates_state_when_pane_is_focused` in `tests/suppress_notify_integration_tests.rs`.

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
| Notification dispatched before state update | Dispatch first, then transition | Transition first, then dispatch | [inferred] The notification is the user-visible, time-sensitive half; the state write involves a transcript read for the anchor and can retry. See Behavioral Quirks for the consequence. |

## Open Questions & Future Decisions

1. **Should `notification_type` become a closed enum with an `Other(String)` arm?** Today it is an `Option<String>` compared against literals in two places (sound lookup here, state mapping in session-state), with no shared list of known values. Forward-compatibility does not require the type to be unstructured.
2. **Should suppression be user-configurable?** There is no setting to disable it. A user on a large monitor who keeps the terminal frontmost while working elsewhere gets no notifications at all, with only an info log to explain it.
3. **Should the two-window case suppress?** The single-window rule is deliberately blunt. Per-window session attribution would be more accurate but needs window-to-session mapping that nothing currently maintains.

### Deferred

1. **Dedup on suppressed notifications (`NOTIF-020`).** When a notification is suppressed, `send_notification()` is never called, so the session's existing pending notification is neither replaced nor dismissed. A stale notification from a moment ago can therefore outlive the event that superseded it. The fix requires a dismissal path that does not go through the send path.

## Technical Debt & Inconsistencies

- Suppression bypasses dedup entirely: because dedup lives inside `send_notification()` and suppression skips that call, a suppressed notification leaves the previous pending one in place (see `NOTIF-020`).
- `get_sound_for_type` re-reads and re-parses `settings.toml` on every notification — a disk read and a TOML parse per request, with no caching.
- The `"tmux"` sentinel filter is duplicated verbatim in the `/notify` and `/navigate` handlers; the same string carries two unrelated meanings (a real terminal app name vs. "runs under tmux").
- `/notify` uses the injectable `tmux_resolver` from state while `/session-add` calls the concrete tmux function directly, so tmux resolution is fakeable on only one of the two paths.
- The route-level dedup tests (`notify_dedup_tests`, `notify_dedup_isolation_tests`) assert the opposite of their names: they pin that the route dispatches once per request and does *not* dedup. The real dedup invariant is untested at any level.
- Suppression tests exercise test doubles (`NoopPlatform` never suppresses, `SuppressingPlatform` always does), verifying the doubles rather than the decision rules. Only the macOS pure decision function has direct unit coverage.
- A notification whose delivery fails inside the platform is lost with no error surfaced to the caller — the response is `200` either way.

## Behavioral Quirks

- **The notification fires before the session is re-checked.** Dispatch happens before the state-transition loop, which re-reads the session. A session removed mid-request still produces a desktop notification, then the state loop finds nothing and exits.
- **Suppressed does not mean unhandled.** A suppressed notification still returns `200`, still resolves and returns a subtitle, and still moves the session's state. Only the delivery is skipped.
- **`404` and `422` mean different things about ordering.** `422` is a deserialization failure — the handler never ran and the session was never looked up. `404` means the body was well-formed but the session is unknown. A malformed body for an unknown session reports `422`.
- **Sound `None` and sound `"none"` are not the same.** `None` means "say nothing about sound" and lets the platform's default behaviour apply; `"none"` is an explicit request for silence.
- **The click-time focus check can disagree with the send-time one.** Both are correct for their moment; a notification that was worth sending can be worth not acting on by the time it is clicked.
- **A subtitle is not evidence the pane still exists.** It is resolved at send time from the pane ID in the request; by click time the pane may be gone, and focusing it will simply fail.

## References

- `notifications-specs.md` — this segment's EARS specs (`NOTIF-*`).
- `docs/intent/platform/` — delivery mechanics, dedup implementation, per-OS focus detection, click handling (`PLAT-*`).
- `docs/intent/settings/` — sound configuration schema and resolution chain (`CFG-*`).
- `docs/intent/session-state/` — the `notification_type` → state mapping (`SESS-005`–`SESS-007`).
- `docs/high-level-design.md` — tenets; the notification half of the "hooks are the fast path" mechanism.
- `src/routes.rs` (`notify`), `src/platform/mod.rs` (`Platform::send_notification`, `should_suppress_notification`), `src/tmux.rs` (`resolve_tmux_context`, `is_pane_focused`), `src/settings.rs` (`get_sound_for_type`).
