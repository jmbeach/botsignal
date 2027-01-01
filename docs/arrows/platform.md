# Arrow: platform

OS-specific mechanics for desktop notifications, terminal activation, tmux pane focus, and focus detection, behind the `Platform` trait.

## Status

**MAPPED** - 2026-08-02. The LLD and 59 EARS specs cover `src/platform/mod.rs`, `src/platform/macos.rs`, `src/tmux.rs`, and `src/icon.rs`. No spec is an open gap. Spec-to-test verification has not been run.

## References

### HLD
- `docs/high-level-design.md` — the click-to-focus goal and the not-a-cross-platform-tool non-goal.

### LLD
- `docs/intent/platform/platform-design.md`
- `docs/intent/platform/decisions/macos-only-platform-support.md`

### EARS
- `docs/intent/platform/platform-specs.md` (59 specs)

### Tests
- `tests/cargo_gating_tests.rs` — target-gated dependency compilation
- `tests/unsupported_platform_warning_tests.rs` — unsupported-platform warning and `DefaultPlatform` selection
- `tests/click_focus_tests.rs` — macOS click-to-focus poll loop scenarios
- `tests/platform_navigate_route_tests.rs` — `navigate_to_pane` via the `/navigate` route
- `tests/pane_focus_tests.rs` — `is_pane_focused` / tmux focus check
- `tests/platform_trait_tests.rs` — `Platform` trait shape and `NoopPlatform` contract
- `tests/platform_notify_route_tests.rs` — `send_notification` via the `/notify` route
- `tests/platform_sound_tests.rs` — sound value passthrough
- `tests/suppress_notification_tests.rs` — the pure suppression functions (macOS)
- `tests/state_platform_tests.rs` — `Arc<dyn Platform>` on `State`
- `tests/suppress_notify_integration_tests.rs` — suppression through the notify route
- `src/platform/macos.rs` (unit tests) — suppression decision, poll-error handling, dismissal order, late dismissals of sends under way, the notification timeout, the 2-second removal limit, and ending notifications at exit within its deadline (against a stand-in `alerter`)
- `tests/command_runner_timeout_tests.rs` — killing a command that outlives its timeout (`PLAT-TMUX-009`)
- `tests/tmux_cleanup_tests.rs` — `focus_tmux_pane` and pane-id validation

### Code
- `src/platform/mod.rs` (`Platform` trait, `DefaultPlatform`, `NoopPlatform`)
- `src/platform/macos.rs` (`MacPlatform`)
- `src/tmux.rs` (`CommandRunner`, pane/app-name validation, `focus_tmux_pane`, `is_pane_focused`)
- `src/icon.rs` (`ensure_icon_on_disk`)
- `src/models.rs` (`State`, which holds the platform and spawns its poll loop)

## Architecture

**Purpose:** Carry the click-to-focus promise end to end on macOS — send a native notification, notice when the user clicks it, bring the terminal application forward, and drive tmux to the right pane — behind one trait so the rest of the daemon never branches on OS and still runs, without notifications, elsewhere.

**Key Components:**
1. `Platform` trait (`src/platform/mod.rs`) — nine methods (`check_prerequisites`, `send_notification`, `run_poll_loop`, `navigate_to_pane`, `should_suppress_notification`, `dismiss_notification`, `dismiss_notification_sent_before`, `has_pending_notification`, `end_notifications`), selected at compile time via `cfg(target_os)` into `MacPlatform` on macOS or `NoopPlatform` elsewhere.
2. `MacPlatform` (`src/platform/macos.rs`) — `alerter_rs`-backed notifications that time out after 4 hours and are ended, with their `alerter` processes, when the daemon exits; a polled click loop over retained handles, Accessibility-API-driven suppression and activation.
3. `NoopPlatform` (`src/platform/mod.rs`) — side-effect-free stand-in for tests and unsupported targets; off macOS it warns on stderr at startup.
4. `src/tmux.rs` — the OS-independent pieces: `CommandRunner` injection seam, pane-id/app-name validation, the three-command focus sequence, and the focus check.
5. `src/icon.rs` — materializes the bundled logo to a cache-dir path so notifications can reference it by file path.

## EARS Coverage

| Category | Spec IDs | Implemented | Deferred | Gaps |
|----------|----------|-------------|----------|------|
| Platform abstraction and selection | PLAT-001 to PLAT-012 | 12 | 0 | 0 |
| macOS — notification dispatch, ending notifications at exit, poll loop, activation, suppression, prerequisites | PLAT-MAC-001 to PLAT-MAC-042 | 39 | 0 | 0 |
| tmux utilities | PLAT-TMUX-001 to PLAT-TMUX-009 | 9 | 0 | 0 |

**Summary:** 60 of 60 specs implemented; no open gaps.

## Key Findings

1. **The Accessibility-denied warning can be filtered out** — it goes through `tracing::warn!`, so a strict `RUST_LOG` hides it, unlike the unsupported-platform warning, which writes unconditionally to stderr.
2. **A terminal that stays in the background can look like a successful navigation** — when the terminal is already running, a failed `open -a` is only logged at debug level, so `navigate_to_pane` still returns `Ok`.
3. **The poll loop thread is unstoppable** — `State::default()` spawns `run_poll_loop` detached with no shutdown handle; constructing `State` twice leaks a second loop, and the macOS loop has no exit condition.
4. **No FFI is tested** — the `MacPlatform` unit tests target only its pure functions (the suppression decision and poll-result evaluation), not `run_poll_loop` itself; NSWorkspace and AX calls bypass `CommandRunner` and are not fakeable.

## Work Required

### Should Fix
1. Write the Accessibility-denied warning unconditionally to stderr, and name the channel in `PLAT-MAC-024`.
2. Give the poll loop thread a shutdown handle instead of spawning it detached from `State::default()`.

### Nice to Have
3. Decide and document a stated fail-open-versus-fail-closed policy, since it currently varies by call (`has_window_on_current_space` fails toward suppressing; `ax_window_count` and `find_app_pid` fail toward notifying).
