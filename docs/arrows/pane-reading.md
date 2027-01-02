# Arrow: pane-reading

Capturing a session's tmux pane and classifying what it shows into a state, a permission mode and a git branch.

## Status

**MAPPED** - 2026-12-24. The LLD and 26 EARS specs were drafted from captures of real Claude Code screens and are implemented, each with a test. Spec-to-test verification by an audit has not been run. Session-state, session-registry, and discovery use its readings.

## References

### HLD
- `docs/high-level-design.md` — the `pane-reading` (PANE) row of the segment table; mechanism 2 (pane reading, primary source of current state).
- `docs/decisions/pane-output-drives-session-state.md`

### LLD
- `docs/intent/pane-reading/pane-reading-design.md`

### EARS
- `docs/intent/pane-reading/pane-reading-specs.md` (26 specs)

### Tests
- `tests/pane_reading_tests.rs` — classification against the fixtures and synthetic screens, and reading through a fake `CommandRunner`
- `tests/fixtures/pane/` — 21 Claude Code screen captures, conversation text replaced with filler
- `tests/unusable_settings_tests.rs` — the daemon's warning about an unusable branch pattern (`PANE-027`)
- `tests/command_runner_timeout_tests.rs` — the platform seam's timeout this segment relies on (PLAT-TMUX-009)

### Code
- `src/pane.rs` (`read_pane`, `classify`, `BranchPattern`)
- `src/tmux.rs` (`run_with_output_timeout`)

## Architecture

**Purpose:** Decide a tmux session's current state from the latest output Claude Code draws for the user, so state no longer depends on the transcript's internal shape.

**Key Components:**
1. Capture — visible screen via `tmux capture-pane -p -J`, killed after 1 second, last 40 lines once blank lines at the bottom are dropped.
2. Classification — dialogs first (question menu, plan approval, permission dialog), then active markers (`esc to interrupt`, spinner line, background-agent line), then idle.
3. Permission mode — the status bar's mode phrase mapped to the hook's `permission_mode` values.
4. Git branch — the first match of the branch pattern in the status line, dropped when the name is cut short. The `branch_pattern` setting replaces the default pattern.

## EARS Coverage

| Category | Spec IDs | Implemented | Deferred | Gaps |
|----------|----------|-------------|----------|------|
| Capture | PANE-001 to PANE-005 | 5 | 0 | 0 |
| Screen landmarks | PANE-006 to PANE-009 | 4 | 0 | 0 |
| State classification | PANE-010 to PANE-018 | 9 | 0 | 0 |
| Permission mode | PANE-020 to PANE-021 | 2 | 0 | 0 |
| Git branch | PANE-022 to PANE-027 | 6 | 0 | 0 |

**Summary:** 26 of 26 specs implemented; no open gaps.

## Work Required

### Must Fix
1. None. Session-state's use of these readings is tracked in `session-state.md`.
