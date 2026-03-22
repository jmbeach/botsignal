## Context

Currently, when Claude asks a question via `AskUserQuestion`, the CLI constructs a `NotifyRequest` with a hardcoded title `"Claude has a question"` and puts the actual question text in the `message` body. The "Claude finished" notification already uses a preview of Claude's last message as the notification body, but both share the pattern of a static title + dynamic body.

On macOS, notification banners prominently show the title. A dynamic title with a question preview gives users faster triage without opening the terminal.

## Goals / Non-Goals

**Goals:**
- Use a truncated preview of the question text as the notification title for AskUserQuestion events
- Keep a sensible fallback when the question text is unavailable

**Non-Goals:**
- Changing the notification body/message field
- Modifying any other notification types (Stop, permission_prompt, etc.)
- Changing the NotifyRequest model or `/notify` endpoint

## Decisions

### Use truncated question as title, prefix with "Q: "

The title will be `"Q: <truncated question>"` (truncated to ~80 chars). The `"Q: "` prefix distinguishes question notifications from other types at a glance.

**Alternative considered**: Use the raw question as title with no prefix. Rejected because it's harder to distinguish from "Claude finished" previews in the notification center.

**Alternative considered**: Keep static title and only change the body. Rejected because the title is the most prominent part of macOS notifications and what the user sees first.

### Truncate title to 80 characters

macOS notification banners show roughly 80-100 characters of title text. Truncating to 80 ensures the preview is fully visible. The full question remains in the message body (truncated to 200 chars as before).

### Fallback title remains "Claude has a question"

When `tool_input.question` is missing from the payload, use `"Claude has a question"` as before. This maintains backward compatibility with unexpected payload formats.

## Risks / Trade-offs

- **Very short questions**: A question like "Yes or no?" will produce title `"Q: Yes or no?"` — short but still useful, better than the generic title.
- **Multiline questions**: The first line of a multiline question may lack full context. Mitigation: we take the full text and truncate, not just the first line, so short questions show fully.
