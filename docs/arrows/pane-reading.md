# Arrow: pane-reading

Capturing a session's tmux pane and classifying what it shows into a state and a permission mode.

## Status

**PARTIAL** - 2026-12-24. The LLD and 19 EARS specs are drafted from captures of real Claude Code screens; no code or tests exist yet (bts-2p0).

## References

### HLD
- `docs/high-level-design.md` — the `pane-reading` (PANE) row of the segment table; mechanism 2 (pane reading, primary source of current state).
- `docs/decisions/pane-output-drives-session-state.md`

### LLD
- `docs/intent/pane-reading/pane-reading-design.md`

### EARS
- `docs/intent/pane-reading/pane-reading-specs.md` (20 specs)

### Tests
- None yet. Fixtures will live in `tests/fixtures/pane/`.

### Code
- None yet. Capture in `src/tmux.rs`; classification in a new module.

## Architecture

**Purpose:** Decide a tmux session's current state from the latest output Claude Code draws for the user, so state no longer depends on the transcript's internal shape.

**Key Components:**
1. Capture — visible screen via `tmux capture-pane -p -J`, killed after 1 second, last 40 lines once blank lines at the bottom are dropped.
2. Classification — dialogs first (question menu, plan approval, permission dialog), then active markers (`esc to interrupt`, spinner line, background-agent line), then idle.
3. Permission mode — the status bar's mode phrase mapped to the hook's `permission_mode` values.

## EARS Coverage

| Category | Spec IDs | Implemented | Deferred | Gaps |
|----------|----------|-------------|----------|------|
| Capture | PANE-001 to PANE-005 | 0 | 0 | 5 |
| Screen landmarks | PANE-006 to PANE-009 | 0 | 0 | 4 |
| State classification | PANE-010 to PANE-018 | 0 | 0 | 9 |
| Permission mode | PANE-020 to PANE-021 | 0 | 0 | 2 |

**Summary:** 0 of 20 specs implemented; 20 open gaps.

## Work Required

### Must Fix
1. Implement PANE-001 to PANE-021, tests first against the fixture captures.
