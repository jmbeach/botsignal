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
- [x] **NOTIF-010**: Before dispatching a notification, the system shall resolve the notification sound for the request's `notification_type` through the settings sound resolver and pass the result to the platform.
- [x] **NOTIF-011**: When the settings sound resolver yields no sound for a notification, the system shall dispatch with no sound specified rather than requesting silence.

## Dedup policy

- [x] **NOTIF-012**: The system shall keep at most one pending notification per `session_id`, replacing a session's outstanding notification when a new one is dispatched for that session.
- [x] **NOTIF-013**: When a notification is dispatched for one session, the system shall leave pending notifications for all other sessions in place.
- [x] **NOTIF-014**: The `/notify` handler shall issue exactly one platform dispatch per accepted request and shall maintain no pending-notification state of its own, leaving dedup to the platform implementation.

## Suppression policy

- [x] **NOTIF-015**: When a notification's session has a tmux pane that is fully focused (tmux session attached, window active, pane active) and the effective terminal application is frontmost, the system shall skip delivery of the desktop notification.
- [x] **NOTIF-016**: When a notification's session has no tmux pane, the effective terminal application is frontmost, and that application has exactly one window, the system shall skip delivery of the desktop notification.
- [x] **NOTIF-017**: If any input to the suppression decision cannot be determined — the pane's focus state, the terminal application's identity, its frontmost status, or its window count — then the system shall deliver the notification.
- [x] **NOTIF-018**: When the system suppresses a notification, it shall log the suppression at info level.
- [x] **NOTIF-019**: When a notification is suppressed, the system shall still respond `200` with the resolved subtitle and shall still apply the `notification_type` state transition.
- [ ] **NOTIF-020**: When a notification is suppressed, the system shall still dismiss the session's existing pending notification and shall not add a new one.
- [x] **NOTIF-021**: When a delivered notification is clicked, the system shall re-evaluate the suppression decision against a fresh focus snapshot and skip the terminal-activation and pane-focus actions when it now resolves to suppressed.

## Dispatch ordering

- [x] **NOTIF-022**: When handling `POST /notify`, the system shall make the suppression decision and dispatch the notification before applying the session's state transition.
