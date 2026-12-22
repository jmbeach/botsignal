# Arrow: platform

OS-specific mechanics for desktop notifications, terminal activation, tmux pane focus, and focus detection, behind the `Platform` trait.

## Status

**MAPPED** - 2026-08-02. The LLD and 42 EARS specs cover `src/platform/mod.rs`, `src/platform/macos.rs`, `src/tmux.rs`, and `src/icon.rs`. One spec is an open gap. Spec-to-test verification has not been run.

## References

### HLD
- `docs/high-level-design.md` — the click-to-focus goal and the not-a-cross-platform-tool non-goal.

### LLD
- `docs/intent/platform/platform-design.md`
- `docs/intent/platform/decisions/macos-only-platform-support.md`

### EARS
- `docs/intent/platform/platform-specs.md` (42 specs)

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
- `tests/tmux_cleanup_tests.rs` — `focus_tmux_pane` and pane-id validation

### Code
- `src/platform/mod.rs` (`Platform` trait, `DefaultPlatform`, `NoopPlatform`)
- `src/platform/macos.rs` (`MacPlatform`)
- `src/tmux.rs` (`CommandRunner`, pane/app-name validation, `focus_tmux_pane`, `is_pane_focused`)
- `src/icon.rs` (`ensure_icon_on_disk`)

## Architecture

**Purpose:** Carry the click-to-focus promise end to end on macOS — send a native notification, notice when the user clicks it, bring the terminal application forward, and drive tmux to the right pane — behind one trait so the rest of the daemon never branches on OS and still runs, without notifications, elsewhere.

**Key Components:**
1. `Platform` trait (`src/platform/mod.rs`) — five methods (`check_prerequisites`, `send_notification`, `run_poll_loop`, `navigate_to_pane`, `should_suppress_notification`), selected at compile time via `cfg(target_os)` into `MacPlatform` on macOS or `NoopPlatform` elsewhere.
2. `MacPlatform` (`src/platform/macos.rs`) — `alerter_rs`-backed notifications, a polled click loop over retained handles, Accessibility-API-driven suppression and activation.
3. `NoopPlatform` (`src/platform/mod.rs`) — side-effect-free stand-in for tests and unsupported targets; off macOS it warns on stderr at startup.
4. `src/tmux.rs` — the OS-independent pieces: `CommandRunner` injection seam, pane-id/app-name validation, the three-command focus sequence, and the focus check.
5. `src/icon.rs` — materializes the bundled logo to a cache-dir path so notifications can reference it by file path.

## EARS Coverage

| Category | Spec IDs | Implemented | Deferred | Gaps |
|----------|----------|-------------|----------|------|
| Platform abstraction and selection | PLAT-001 to PLAT-010 | 10 | 0 | 0 |
| macOS — notification dispatch, poll loop, activation, suppression, prerequisites | PLAT-MAC-001 to PLAT-MAC-024 | 23 | 0 | 1 |
| tmux utilities | PLAT-TMUX-001 to PLAT-TMUX-008 | 8 | 0 | 0 |

**Summary:** 41 of 42 specs implemented; 1 open gap.

## Key Findings

1. **macOS drops a click on a transient error** — `PLAT-MAC-011` is open: `try_wait()` returning `Err` is treated as "done," and the pending notification handle is discarded along with the user's click, with no retry.
2. **The Accessibility-denied warning can be filtered out** — it goes through `tracing::warn!`, so a strict `RUST_LOG` hides it, unlike the unsupported-platform warning, which writes unconditionally to stderr.
3. **A failed navigation looks like success** — `POST /navigate` responds `200` when `navigate_to_pane` errors (`REG-029`), and `NoopPlatform` returns `Ok(())` without navigating.
4. **The poll loop thread is unstoppable** — `State::default()` spawns `run_poll_loop` detached with no shutdown handle; constructing `State` twice leaks a second loop, and the macOS loop has no exit condition.
5. **No FFI is tested** — the five `MacPlatform` unit tests all target the pure suppression function; NSWorkspace and AX calls bypass `CommandRunner` and are not fakeable.

## Work Required

### Must Fix
1. `PLAT-MAC-011` — retain the pending notification entry on a `try_wait()` error instead of discarding it, so a transient error does not lose the user's click.

### Should Fix
2. Write the Accessibility-denied warning unconditionally to stderr, and name the channel in `PLAT-MAC-024`.
3. Give the poll loop thread a shutdown handle instead of spawning it detached from `State::default()`.

### Nice to Have
4. Decide and document a stated fail-open-versus-fail-closed policy, since it currently varies by call (`has_window_on_current_space` fails toward suppressing; `ax_window_count` and `find_app_pid` fail toward notifying).
