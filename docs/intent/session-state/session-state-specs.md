---
parent: high-level-design
prefix: SESS
---

# Session State — EARS Specs

## State model & registration

- [x] **SESS-002**: The system shall track a `current_state` for each session, taking one of the four session states the HLD names (`docs/high-level-design.md` § Approach, *Session states*): `active`, `idle`, `waiting_for_user` or `waiting_for_permission`; the field MAY be null for sessions inserted without inference.
- [x] **SESS-003**: When a session is registered via `POST /session-add`, unless SESS-049 keeps its recorded state, the system shall set `current_state` from a pane reading of its tmux pane when it owns that pane (SESS-028) and the reading reports a state, otherwise by transcript inference when a transcript path is supplied, and otherwise to `active`.
- [x] **SESS-049**: If, between the arrival of a `POST /session-add` request and the moment it stores the session, the system wrote that session's `current_state` for a `/notify` or `/state-update` request, whether or not the write changed the state, and the session has had a record ever since that write, then the system shall store the session with the `current_state` that its record holds at that moment, whatever wrote that value.
- [x] **SESS-011**: When a session is discovered at daemon startup, the system shall set `current_state` from a pane reading of its tmux pane when it owns that pane (SESS-028) and the reading reports a state, otherwise by transcript inference when it has a transcript path, and otherwise to `active`, taking one pane reading per session for both its state and its permission mode (DISC-017), with the readings for different sessions taken concurrently.

## Hook-driven transitions

- [x] **SESS-005**: When `POST /notify` carries `notification_type` `"stop"`, `"idle_prompt"` or `"auth_success"` for a known session, the system shall set that session's `current_state` to `idle`.
- [x] **SESS-006**: When `POST /notify` carries `notification_type` `"permission_prompt"` for a known session, the system shall set that session's `current_state` to `waiting_for_permission`.
- [x] **SESS-007**: When `POST /notify` carries a `notification_type` other than `"stop"`, `"idle_prompt"`, `"auth_success"` and `"permission_prompt"`, or none, for a known session, the system shall set that session's `current_state` to `waiting_for_user`.
- [x] **SESS-008**: When `POST /state-update` carries a valid state for a known session, the system shall set that session's `current_state` to it; for an unknown session the system shall respond `404`.
- [x] **SESS-009**: If `POST /state-update` carries a state outside the valid set, then the system shall respond `400` and mutate nothing.
- [x] **SESS-010**: When a `/notify` or `/state-update` request resolves to the session's current state (idempotent call), the system shall refresh the session's `last_updated` and shall not advance the state-change anchors.
- [x] **SESS-042**: When a `POST /state-update` request moves a session into `active` from a different state, the system shall report to the notifications segment that the session became active, with the time the request wrote the state, after releasing the state lock.

## Transcript inference (the fallback for sessions without a readable pane)
- [x] **SESS-012**: During transcript state inference, when the last meaningful entry is an assistant message with `stop_reason` `end_turn` or `stop_sequence`, the system shall infer `idle`.
- [x] **SESS-004**: During transcript state inference, when the last meaningful entry is a user message whose content is exactly `[Request interrupted by user]` (string form or array content block), the system shall infer `idle`.
- [x] **SESS-013**: During transcript state inference, when the last meaningful entry is any other user message, the system shall infer `active`.
- [x] **SESS-014**: During transcript state inference, when the last meaningful entry is an assistant message with `stop_reason` `tool_use`, the system shall infer `waiting_for_user` when its content contains an `AskUserQuestion` tool use and `waiting_for_permission` otherwise.
- [x] **SESS-015**: During transcript state inference, the system shall skip (continue scanning past) assistant entries without a `stop_reason` (still streaming) and entries of non-message types.
- [x] **SESS-016**: During transcript state inference, the system shall skip user entries marked `isMeta` and user entries whose string content contains local-command markup (`<command-name>`, `<local-command-stdout>`, or `<local-command-caveat>`).
- [x] **SESS-017**: If the transcript is empty, missing, unreadable, or contains only malformed lines, then transcript state inference shall return `active`.

## State poller

- [x] **SESS-018**: Starting 2 seconds after its previous cycle finishes, the state poller shall evaluate each session that has a tmux pane or a transcript path, and shall apply the state it obtains when that state differs from the session's stored state.
- [x] **SESS-033**: Within one state poller cycle, the system shall take the pane readings for different panes concurrently, so that one capture running to its timeout does not delay the others.
- [x] **SESS-019**: While a session evaluated by the state poller takes its state from transcript inference and its transcript modification time is not newer than its `last_updated`, the state poller shall skip re-inference for that session, except on the first evaluation after the session's state source changed from the pane reading to transcript inference, when it shall run inference regardless.

- [x] **SESS-040**: When the state poller applies a state change to a session from a readable pane reading, and before that cycle the state source the poller had recorded for the session was the pane reading, the system shall report the change and its new state to the notifications segment after releasing the state lock.
- [x] **SESS-043**: The state poller shall record, for each session, the state source used by each of its cycles that reaches the apply phase for that session, including a cycle whose pane reading SESS-025 holds back and an unreadable reading that keeps the session on the pane (SESS-036), and no `/notify`, `/state-update` or `/session-add` request shall change that record.
- [x] **SESS-041**: The state poller shall not report to the notifications segment a change into a state other than `active` inferred from the transcript fallback, a change into a state other than `active` applied from a pane reading when the poller had recorded no state source or the transcript for that session before that cycle, or an update dropped in its apply phase.
- [x] **SESS-044**: When the state poller applies a change of a session into `active` from a readable pane reading, whatever state source it had recorded for the session before that cycle, or from the transcript fallback, the system shall report to the notifications segment that the poller moved the session into `active`, with the time that cycle's snapshot was taken, after releasing the state lock.

## State source selection

- [x] **SESS-023**: When the state poller evaluates a session that owns its tmux pane (SESS-028) and the pane reading reports a state, the system shall take the session's state from the pane reading, provided the session still owns the pane when the state is applied.
- [x] **SESS-024**: When the state poller evaluates a session that has no tmux pane, names a pane it does not own, or whose pane readings have been unreadable on 3 consecutive evaluations (counted afresh after a change of pane, SESS-046), the system shall take the session's state from transcript inference.
- [x] **SESS-034**: When the state poller would take a session's state from transcript inference and the session has no transcript path, the system shall leave the session's `current_state` unchanged.
- [x] **SESS-038**: If a `POST /session-add`, `/notify` or `/state-update` request writes a session's record after the state poller took its snapshot of that session in a cycle, however early the request arrived, then the state poller shall not apply that cycle's state, permission-mode or git-branch update to that session.
- [x] **SESS-036**: While a session that owns its tmux pane has had fewer than 3 consecutive unreadable pane readings (counted afresh after a change of pane, SESS-046), the state poller shall leave that session's `current_state` unchanged and keep the pane as its state source.
- [x] **SESS-037**: When the state poller takes a pane reading that reports the screen as unrecognised (PANE-018) for a session that owns the pane, the system shall leave that session's `current_state` unchanged, keep the pane as its state source, and emit an `info`-level log once, naming the session, until a pane reading for that session next reports a state or a `POST /session-add` request stores the session with a `tmux_pane` different from the one in the record it replaces, a null `tmux_pane` counting as different from any pane.
- [x] **SESS-025**: While fewer than 3 seconds have passed since the system last successfully handled a `/notify` or `/state-update` request for a session, including one that left its `current_state` unchanged, the state poller shall leave that session's `current_state` unchanged, taking it neither from a pane reading nor from transcript inference, including when the request is handled while a poller cycle is already under way.
- [x] **SESS-046**: When a `POST /session-add` request stores a session with a `tmux_pane` different from the one in the record it replaces, a null `tmux_pane` counting as different from any pane, the system shall count that session's consecutive unreadable pane readings (SESS-024, SESS-036) from zero.
- [x] **SESS-047**: When a `POST /session-add` request stores a session with the same `tmux_pane` as the record it replaces, the system shall keep that session's count of consecutive unreadable pane readings (SESS-024, SESS-036) and its record of having logged an unrecognised screen (SESS-037).
- [x] **SESS-026**: When the state source the poller uses for a session changes from the pane reading to transcript inference, or back, the system shall emit an `info`-level log of the change, naming the session and the reason; a session that owns a tmux pane and whose first 3 evaluations find the pane unreadable counts as such a change.
- [x] **SESS-027**: When the state poller first evaluates a session that has no tmux pane, the system shall emit an `info`-level log, once, that the session's state comes from transcript inference.

## Pane ownership

- [x] **SESS-028**: When a session is registered via `POST /session-add` or discovered at daemon startup with a tmux pane, the system shall record that session as the pane's owner before taking the session's first pane reading, replacing any earlier owner of that pane unless that owner's recorded process is still running and the registering session's process is known to be a different one (a Claude process started from within the owner's session); when several sessions discovered at the same startup name one pane, the session of the most recently started process shall own it.
- [x] **SESS-029**: When the state poller evaluates a session that names a tmux pane another session owns, the system shall emit an `info`-level log of the conflict, naming both sessions, once for each pair of sessions.
- [x] **SESS-039**: When the state poller first evaluates a session that names a tmux pane no session owns, the system shall emit an `info`-level log, once for that session and pane, naming both, that the session's state comes from transcript inference because the pane has no owner.
- [x] **SESS-030**: When a session that owns a tmux pane is removed, the system shall leave that pane without an owner until another session is registered or discovered with it.
- [x] **SESS-045**: When a `POST /session-add` request stores a session, the system shall, in the same critical section, leave every tmux pane that the session owns, other than the `tmux_pane` of the stored record, without an owner until a session is registered or discovered with it, including when the stored record has no `tmux_pane` or names a pane that a different session owns.
- [x] **SESS-048**: If a `POST /session-add` request is not stored because a newer session has overtaken it (REG-042), then the system shall leave the session the owner of the pane that its existing record names, if it owned that pane when the request arrived and no other session has claimed it since.

## Permission mode from the pane

- [x] **SESS-031**: When the state poller takes a readable pane reading of a pane the session owns and the reading reports a permission mode different from the session's `permission_mode`, the system shall set the session's `permission_mode` to the reported mode, whether or not its state also changed and including while SESS-025 holds its state, and shall not change its `last_updated` for a permission-mode change alone.
- [x] **SESS-035**: When a pane reading taken by the state poller reports no permission mode, the system shall leave the session's `permission_mode` unchanged.

## Git branch from the pane

- [x] **SESS-051**: When the state poller applies a pane reading that reports a git branch (PANE-022) different from the session's `branch`, null included, whether the reading also reports a state or an unrecognised screen (PANE-018), and the session still owns the pane at that moment, unless SESS-038 applies, the system shall set the session's `branch` to the reported branch, whether or not its state also changed and including while SESS-025 holds its state, and shall not change its `last_updated` for a branch change alone.
- [x] **SESS-052**: When a pane reading taken by the state poller reports no git branch, the system shall leave the session's `branch` unchanged.
- [x] **SESS-053**: While a session has no tmux pane or does not own the pane it names, the state poller shall leave that session's `branch` unchanged.
- [x] **SESS-054**: When the state poller applies a pane reading that reports `active` or `idle` and no git branch for a session whose `branch` is not null, the system shall emit an `info`-level log, naming the session, that no whole branch name can be read from its pane and the last known one is kept, once until the session is removed or a `POST /session-add` request stores the session with a `tmux_pane` different from the one in the record it replaces, a null `tmux_pane` counting as different from any pane.

## Bookkeeping

- [x] **SESS-032**: The system shall keep the session-state segment's bookkeeping (pane owners, the time the system last accepted a `/notify` or `/state-update` request for each session, each session's run of unreadable pane readings, the state source each session's last applied cycle used, when each session's record was last written by a request, and which source switches, conflicts, unowned panes, unrecognised screens and panes showing no branch have been logged) in a session-state field of `State`, not on the `Session` record, and shall not expose it in `GET /status`.

## State-change anchors

- [x] **SESS-001**: Each session shall carry the anchor pair `prev_state_change_message_uuid` and `last_state_change_message_uuid`; on every real `current_state` transition — via `/notify`, `/state-update`, or the state poller — the system shall, together with the state write, set `prev` to the `last` that the session's record holds at that write and set `last` to the uuid of the newest uuid-bearing transcript entry, read just before that write (null when the read completes and finds none, TRANS-007), unless SESS-050 keeps `last`, initialize `last` from the transcript (null when that read finds no uuid or does not complete, or the session has no transcript path) and `prev` to null when a session is discovered or is registered via `POST /session-add` without already having a record, leave both unchanged when a session that has a record is registered again, even if that registration sets a different `current_state`, and always include both fields in `GET /status`.
- [x] **SESS-050**: If, on a real `current_state` transition via `/notify`, `/state-update` or the state poller, the session has no transcript path or the read of its newest transcript uuid returns the not-completed result (TRANS-019, TRANS-025), then the system shall set `prev_state_change_message_uuid` to the value that `last_state_change_message_uuid` holds in the session's record at the moment the new state is written, and shall leave `last_state_change_message_uuid` at that value, null included.
