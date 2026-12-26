---
parent: high-level-design
prefix: NOTIF
---

# Notifications — EARS Specs

## Notification data model

- [x] **NOTIF-001**: A notification shall consist of `session_id`, `message`, `title`, and an optional `notification_type`, and shall carry no platform-specific fields.

## POST /notify contract

- [x] **NOTIF-002**: If a `POST /notify` request omits `session_id`, `message`, or `title`, then the endpoint shall respond `422` without dispatching a notification and without changing session state.
- [x] **NOTIF-003**: If a `POST /notify` request names a session that is not currently tracked, then the endpoint shall respond `404` without dispatching a notification.
- [x] **NOTIF-004**: When `POST /notify` is received for a known session, the endpoint shall respond `200` with a JSON body containing the resolved `subtitle`, which shall be null when no tmux context was resolved.
- [x] **NOTIF-005**: When `POST /notify` carries a `notification_type` of `permission_prompt`, `idle_prompt`, `auth_success`, `elicitation_dialog`, `stop`, an unrecognized value, or no value at all, the endpoint shall accept the request and dispatch the notification.

## Presentation resolution

- [x] **NOTIF-006**: When a `POST /notify` request carries a `tmux_pane`, the system shall resolve that pane's tmux session and window names on demand and use `"<session> [<window>]"` as the notification subtitle.
- [x] **NOTIF-007**: When resolving the `/notify` subtitle and the pane's tmux window name is empty, the system shall use the tmux session name alone as the subtitle, with no brackets.
- [x] **NOTIF-008**: If a `POST /notify` request has no `tmux_pane`, or tmux is unavailable, or the pane cannot be resolved, then the system shall dispatch the notification with no subtitle and respond `200`.
- [x] **NOTIF-009**: When dispatching a notification, the system shall use the session's own `terminal_app` as the effective terminal application, except when that value is absent or is the `"tmux"` sentinel, in which case it shall use the daemon's configured default terminal.
- [x] **NOTIF-010**: Before dispatching a notification for a `POST /notify` request, the system shall resolve the notification sound for the request's `notification_type` through the settings sound resolver and pass the result to the platform.
- [x] **NOTIF-011**: When the settings sound resolver yields no sound for a notification, the system shall dispatch with no sound specified rather than requesting silence.

## Dedup policy

- [x] **NOTIF-012**: The system shall keep at most one pending notification per `session_id`, replacing a session's outstanding notification when a new one is dispatched for that session.
- [x] **NOTIF-013**: When a notification is dispatched for one session, the system shall leave pending notifications for all other sessions in place.
- [x] **NOTIF-014**: For each accepted `POST /notify` request, the system shall make exactly one platform delivery call — `send_notification` when the notification is not suppressed, `dismiss_notification` when it is — and shall maintain no pending-notification state of its own, leaving dedup to the platform implementation.
- [x] **NOTIF-023**: When the system sends a notification for a `POST /notify` request, it shall pass the platform, as the state the notification announces, the state the request's `notification_type` moves the session to (SESS-005, SESS-006, SESS-007).
- [x] **NOTIF-024**: When handling `POST /notify`, the system shall send the notification without asking the platform whether one is already pending for the session.

## Suppression policy

- [x] **NOTIF-015**: When a notification's session has a tmux pane that is fully focused (tmux session attached, window active, pane active) and the effective terminal application is frontmost, the system shall skip delivery of the desktop notification.
- [x] **NOTIF-016**: When a notification's session has no tmux pane, the effective terminal application is frontmost, and that application has exactly one window, the system shall skip delivery of the desktop notification.
- [x] **NOTIF-017**: If any input to the suppression decision cannot be determined — the pane's focus state, the terminal application's identity, its frontmost status, or its window count — then the system shall deliver the notification.
- [x] **NOTIF-018**: When the system suppresses a notification, whether for a `POST /notify` request or a pane-detected change, it shall log the suppression at info level.
- [x] **NOTIF-019**: When a notification is suppressed, the system shall still respond `200` with the resolved subtitle and shall still apply the `notification_type` state transition.
- [x] **NOTIF-020**: When a notification is suppressed, whether for a `POST /notify` request or a pane-detected change, the system shall dismiss the session's pending notification and shall not add a new one.
- [x] **NOTIF-021**: When a delivered notification is clicked, the system shall re-evaluate the suppression decision against a fresh focus snapshot and skip the terminal-activation and pane-focus actions when it now resolves to suppressed.

## Pane-detected changes

- [x] **NOTIF-025**: When the state poller reports a pane-detected change (SESS-040) or a move into `active` (SESS-044) for a session that, when the system handles the report, is no longer tracked or no longer holds the reported state, the system shall neither send nor dismiss a notification for that report.
- [x] **NOTIF-026**: When the state poller reports a pane-detected change of a session into `idle`, `waiting_for_user` or `waiting_for_permission`, the system shall make the suppression decision (NOTIF-015, NOTIF-016, NOTIF-017) against the session's own `tmux_pane` and its effective terminal application (NOTIF-009), and shall ask the platform whether a notification is pending only when the change is not suppressed.
- [x] **NOTIF-027**: When a pane-detected change of a session into `idle`, `waiting_for_user` or `waiting_for_permission` is not suppressed and the platform reports a pending notification for that session announcing the reported state, the system shall neither send nor dismiss a notification.
- [x] **NOTIF-028**: When a pane-detected change of a session into `idle`, `waiting_for_user` or `waiting_for_permission` is not suppressed and the platform reports no pending notification for that session announcing the reported state, the system shall send one notification for that session announcing the reported state.
- [x] **NOTIF-029**: When the system sends a notification for a pane-detected change into `idle`, it shall use the title `Claude finished`, the body `Waiting for your next prompt`, and the sound the settings sound resolver gives for `notification_type` `stop`.
- [x] **NOTIF-030**: When the system sends a notification for a pane-detected change into `waiting_for_permission`, it shall use the title `Claude needs permission`, the body `Waiting for you to approve a tool`, and the sound the settings sound resolver gives for `notification_type` `permission_prompt`.
- [x] **NOTIF-031**: When the system sends a notification for a pane-detected change into `waiting_for_user`, it shall use the title `Claude has a question`, the body `Waiting for your answer`, and the sound the settings sound resolver gives for no `notification_type`.
- [x] **NOTIF-032**: When the system sends a notification for a pane-detected change, it shall use as the subtitle `"<session> [<window>]"` resolved on demand from the session's own `tmux_pane`, or the tmux session name alone when the window name is empty, and no subtitle when the session has no `tmux_pane` or the pane cannot be resolved.

## Becoming active

- [x] **NOTIF-033**: When the state poller reports that it moved a session into `active` (SESS-044), the system shall call the platform's `dismiss_notification_sent_before` for the session with the time the report carries, whether or not a notification is known to be pending, and send none, without making the suppression decision.
- [x] **NOTIF-034**: When session-state reports that a `POST /state-update` request moved a session into `active` (SESS-042), the system shall call the platform's `dismiss_notification_sent_before` for the session with the time the report carries, whether or not a notification is known to be pending, and send none.

## Leaving the registry

- [x] **NOTIF-035**: When the session registry reports that it removed a session (REG-049), the system shall call the platform's `dismiss_notification_sent_before` for that session with the removal time the report carries, whether or not a notification is known to be pending, and shall itself send no notification, without making the suppression decision.
- [x] **NOTIF-036**: When the session registry reports that it removed a session (REG-049), the system shall make the `dismiss_notification_sent_before` call on a new thread started for that removal and return to the registry without waiting for that call.
- [x] **NOTIF-037**: If the thread for a removal's dismissal (NOTIF-036) cannot be started, then the system shall write one line to stderr, regardless of log-level configuration, naming the session and the error, and return to the registry without dismissing.

## Dispatch ordering

- [x] **NOTIF-022**: When handling `POST /notify`, the system shall make the suppression decision and dispatch the notification before applying the session's state transition.
