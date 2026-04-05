## Context

When Claude Code is interrupted by the user (e.g., Ctrl+C), it writes a user-type JSONL entry with content `[Request interrupted by user]`. The `infer_session_state` function iterates transcript entries in reverse and returns `"active"` for any non-meta, non-command user message. The interrupt entry doesn't match any skip patterns, so it's treated as a real user prompt — implying the assistant is working on it.

Evidence from transcript `83b7ca99`:
```
type=user  content="[{'type': 'text', 'text': '[Request interrupted by user]'}]"
```

This is the last entry, and it causes the session to show as "Active" indefinitely.

## Goals / Non-Goals

**Goals:**
- Correctly infer interrupted sessions as `idle`
- Minimal, targeted fix in the inference function

**Non-Goals:**
- Restructuring the state poller architecture
- Changing the mtime comparison logic (the timestamp mismatch between hooks and poller is a separate, lower-priority concern)
- Adding new session states like "interrupted"

## Decisions

### Decision 1: Treat `[Request interrupted by user]` as idle

Add a check in `infer_session_state` to detect user messages containing `[Request interrupted by user]` and return `"idle"` immediately. An interrupted session is at the prompt waiting for input — this is the same as idle.

**Why idle and not a new state?** The session is genuinely idle — it's sitting at the prompt. Adding a new `"interrupted"` state would require changes across the UI, WebSocket events, and spec without adding meaningful information.

**Why not skip the entry like meta/command entries?** Skipping would cause the function to walk further back in the transcript and infer state from an older entry, which could return any state (active, waiting_for_permission, etc.). The correct state is definitively `idle` — the session was interrupted and is now at the prompt.

### Decision 2: Handle array-format content

The interrupt entry uses array-format content (`[{"type": "text", "text": "[Request interrupted by user]"}]`), not a plain string. The existing `.as_str()` extraction returns `None` for arrays, so this entry is silently skipped. Add array content extraction in the user-message branch to handle this format. This extraction is scoped to the interrupt check only — existing command-skip logic (which uses `.as_str()`) is left untouched.

### Decision 3: Exact match on the interrupt string

Use an exact string match (`== "[Request interrupted by user]"`) rather than `.contains()`. This is a known exact string from Claude Code — no reason to be loose about it.

### Decision 4: Placement after existing command-skip checks

The interrupt check goes **after** the existing meta-skip and command-skip checks, right before `return "active"`. This keeps existing behavior completely untouched and makes the new logic an additive branch.

## Risks / Trade-offs

- **[Risk] Claude Code changes the interrupt message text** → Low risk; this is a well-established convention. If it changes, the worst case is reverting to current behavior (showing "active").
- **[Risk] Other messages could contain this string** → Mitigated by using exact match instead of substring contains.
