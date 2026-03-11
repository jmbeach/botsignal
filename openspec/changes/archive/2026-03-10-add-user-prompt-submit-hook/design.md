## Context

The session state tracking feature (just landed) tracks `current_state` for each session. The Stop hook sets state to `idle` when Claude finishes, but nothing transitions it back to `active` when the user sends a new message. The `UserPromptSubmit` hook event in Claude Code fires when the user submits a prompt, before Claude processes it — perfect for this transition.

The existing `/state-update` endpoint already supports setting arbitrary valid states. We just need a CLI entry point to call it from a hook.

## Goals / Non-Goals

**Goals:**
- Add a `state-active` CLI subcommand that reads the hook payload and sets the session to `active` via `/state-update`
- Document the `UserPromptSubmit` hook configuration

**Non-Goals:**
- No new API endpoints — reuse existing `/state-update`
- No changes to the state machine logic or valid states
- No changes to the daemon

## Decisions

### Decision 1: New subcommand vs. reusing existing subcommands

Add a dedicated `state-active` subcommand rather than a generic `state-update` CLI command.

**Rationale**: The hook config needs a simple one-liner command. A dedicated `state-active` subcommand is cleaner than `claudewatch state-update --state active`. It follows the same pattern as `session-add`, `session-remove`, and `notify` — each is a thin CLI wrapper around a POST endpoint.

**Alternatives considered**: A generic `claudewatch state-update <state>` subcommand was considered but adds unnecessary flexibility at the CLI level when the only use case is setting `active` from the `UserPromptSubmit` hook.

### Decision 2: Hook payload handling

The `UserPromptSubmit` hook receives the same base payload as other hooks (`session_id`, `transcript_path`, `cwd`, `permission_mode`). The subcommand reads `session_id` from stdin and POSTs `{ session_id, state: "active" }` to `/state-update`.

**Rationale**: Consistent with how `session-add` and `session-remove` work — read stdin, extract what's needed, POST to daemon.

## Risks / Trade-offs

- **[Rapid-fire state updates]** → If the user sends messages quickly, multiple `/state-update` calls happen in rapid succession. **Mitigation**: Setting `active` is idempotent — multiple calls to set the same state are harmless.

- **[Hook not configured]** → If the user doesn't add the `UserPromptSubmit` hook, sessions will stay `idle` after Stop. **Mitigation**: Document the hook setup clearly. The feature degrades gracefully — state is still "last known."
