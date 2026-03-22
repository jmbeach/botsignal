## Why

When Claude asks a question via `AskUserQuestion`, the macOS notification title is always the generic "Claude has a question". The "Claude finished" notification already shows a preview of Claude's last message, but question notifications don't follow this pattern. Users should see what Claude is asking directly in the notification title so they can triage without switching windows.

## What Changes

- Replace the hardcoded `"Claude has a question"` notification title with a truncated preview of the actual question text (e.g., `"Q: What database should we use for..."`)
- Keep `"Claude has a question"` as the fallback title only when the question text cannot be extracted from the hook payload

## Capabilities

### New Capabilities

_(none — this modifies existing notification behavior)_

### Modified Capabilities

- `notify-cli`: The CLI's PreToolUse/AskUserQuestion branch will use the question text as the notification title instead of a hardcoded string

## Impact

- **Code**: `src/main.rs` — the `PreToolUse` → `AskUserQuestion` notification construction (lines ~299-323)
- **Tests**: `tests/notify_tests.rs` — any tests asserting the hardcoded title string will need updating
- **No API changes**: The `NotifyRequest` model and `/notify` endpoint are unchanged; only the values passed differ
