# Arrow: notifications

The `POST /notify` contract, notifying on pane-detected state changes, subtitle and sound resolution, and the dedup and suppression *policies* the platform layer implements.

## Status

**MAPPED** - 2026-08-02. The LLD and EARS specs were first drafted from a line-by-line reading of the `/notify` handler and the policy it delegates; the pane-detected path, its dismissals, and the dismissal when a session is removed were designed and built tests-first. No open gaps. Spec-to-test verification has not been run.

## References

### HLD
- `docs/high-level-design.md` — the `notifications` (NOTIF) row of the segment table; the goal that a finished or questioning session produces a notification within seconds.

### LLD
- `docs/intent/notifications/notifications-design.md`

### EARS
- `docs/intent/notifications/notifications-specs.md` (37 specs)

### Tests
- `tests/notify_tests.rs` — the `/notify` contract and status codes
- `tests/notify_dedup_tests.rs`, `tests/notify_dedup_isolation_tests.rs` — route-level dispatch behaviour
- `tests/notify_sound_tests.rs` — sound resolution passed through to the platform
- `tests/platform_notify_route_tests.rs`, `tests/settings_tests.rs` — what `/notify` passes to the platform
- `tests/click_focus_tests.rs` — the pane and effective terminal `/notify` hands to the platform (`NOTIF-004`, `NOTIF-009`)
- `tests/suppress_notification_tests.rs`, `tests/suppress_notify_integration_tests.rs` — suppression, against test doubles
- `tests/pane_notification_tests.rs` — pane-detected notifications, dismissals on becoming active and when suppressed, and the poller's and `/state-update`'s reports, against a recording platform
- `tests/removal_notification_tests.rs` — dismissing a removed session's notification, by each removal path, on a thread of its own, and the warning when that thread cannot start

### Code
- `src/notify.rs` (`dispatch`, `pane_change`, `became_active`, `session_removed`)
- `src/routes.rs` (`notify`)
- `src/models.rs` (`NotifyRequest`)
- `src/platform/mod.rs` (`Platform::send_notification`, `should_suppress_notification`, `dismiss_notification`, `has_pending_notification`)
- `src/platform/macos.rs` (dedup, the suppression decision, and the pending queue)
- `src/tmux.rs` (`resolve_tmux_context`, `is_pane_focused`)
- `src/settings.rs` (`get_sound_for_type`)

## Architecture

**Purpose:** Own the policy half of notification delivery — what a notification is, when one should not be shown, and which sound and subtitle it carries — leaving the mechanics to the platform segment.

**Key Components:**
1. The notification model — `session_id`, `message`, `title`, optional `notification_type`, with no platform-specific fields.
2. Subtitle resolution — the pane's tmux session and window names, rendered `"<session> [<window>]"`.
3. Effective terminal resolution — the session's own `terminal_app`, except when it is absent or the `"tmux"` sentinel.
4. Sound resolution — delegated to the settings resolver, with `None` and `"none"` carrying different meanings.
5. Dedup policy — at most one pending notification per session, implemented inside the platform's `send_notification`.
6. Suppression policy — skip delivery, and dismiss what is showing, when the user is demonstrably already looking at the pane, failing open on any unknown input.
7. Pane-detected changes — a change the poller reads from the pane into a notifying state sends a notification unless one for the same state is showing; becoming `active` dismisses.

## EARS Coverage

| Category | Spec IDs | Implemented | Deferred | Gaps |
|----------|----------|-------------|----------|------|
| Notification data model | NOTIF-001 | 1 | 0 | 0 |
| `POST /notify` contract | NOTIF-002 to NOTIF-005 | 4 | 0 | 0 |
| Presentation resolution | NOTIF-006 to NOTIF-011 | 6 | 0 | 0 |
| Dedup policy | NOTIF-012 to NOTIF-014, NOTIF-023, NOTIF-024 | 5 | 0 | 0 |
| Suppression policy | NOTIF-015 to NOTIF-021 | 7 | 0 | 0 |
| Pane-detected changes | NOTIF-025 to NOTIF-032 | 8 | 0 | 0 |
| Becoming active | NOTIF-033, NOTIF-034 | 2 | 0 | 0 |
| Dispatch ordering | NOTIF-022 | 1 | 0 | 0 |

**Summary:** 34 of 34 specs implemented; no open gaps; none deferred.

## Key Findings

1. **The dedup tests assert the opposite of their names.** `notify_dedup_tests` and `notify_dedup_isolation_tests` pin that the route dispatches once per request and does *not* dedup — which is `NOTIF-014`, a real requirement, but it means the dedup invariant of `NOTIF-012` and `NOTIF-013` is untested at any level.
2. **Suppression tests exercise test doubles rather than decision rules.** `NoopPlatform` never suppresses and `SuppressingPlatform` always does, so the tests verify the doubles. Only the macOS pure decision function has direct unit coverage; `NOTIF-015` to `NOTIF-017` are not pinned as rules.
3. **`get_sound_for_type` re-reads and re-parses `settings.toml` on every notification** — a disk read and a TOML parse per request, with no caching (see `settings.md`).
4. **The `"tmux"` sentinel filter is written twice**: `notify::effective_terminal_app` serves `/notify` and pane-detected changes, and `/navigate` keeps its own copy; and the same string carries two unrelated meanings: a real terminal app name, and "route focus through tmux".
5. **tmux resolution is fakeable on only one of two paths** — `/notify` uses the injectable `tmux_resolver` from state while `/session-add` calls the concrete tmux function directly (see `session-registry.md`).
6. **A failed delivery is invisible to the caller** — a notification whose dispatch fails inside the platform is lost and the response is `200` either way.
7. **The notification fires before the session is re-checked** — dispatch happens before the state-transition loop (`NOTIF-022`), so a session removed mid-request still produces a desktop notification (or, suppressed, a dismissal) and the state loop then finds nothing.
8. **Suppressed does not mean unhandled** — a suppressed notification still returns `200`, still resolves a subtitle, and still moves the session's state (`NOTIF-019`). Only delivery is skipped.
9. **Sound `None` and sound `"none"` are not the same** — `None` says nothing about sound and lets the platform default apply; `"none"` is an explicit request for silence (`NOTIF-011`).
10. **The click-time focus check can disagree with the send-time one** (`NOTIF-021`), and that is intended; both are correct for their moment.

## Work Required

### Should Fix
1. Test the dedup invariant (`NOTIF-012`, `NOTIF-013`) somewhere. Today no level of the stack pins it, and two tests named for it assert something else.
2. Test the suppression decision rules directly, rather than through always-suppress / never-suppress doubles.
3. Surface a platform delivery failure to the caller instead of returning `200` unconditionally.
4. Route `/session-add`'s tmux resolution through the injectable resolver, so both paths are fakeable.

### Nice to Have
5. Have `/navigate` use `notify::effective_terminal_app` instead of its own copy of the `"tmux"` sentinel filter.
6. Cache the sound resolution so a notification does not cost a disk read and a TOML parse (coordinate with `settings.md`).
