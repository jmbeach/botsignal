## 1. Core Implementation

- [ ] 1.1 In `src/main.rs`, change the `PreToolUse`/`AskUserQuestion` branch to build the notification title from the question text: prefix with `"Q: "`, truncate to 80 chars using `truncate_message`, and fall back to `"Claude has a question"` when the question is absent
- [ ] 1.2 Keep the `message` body as-is (question truncated to 200 chars)

## 2. Tests

- [ ] 2.1 Update existing tests in `tests/notify_tests.rs` that assert the hardcoded `"Claude has a question"` title to expect the new `"Q: ..."` format
- [ ] 2.2 Add test for AskUserQuestion with missing question text (fallback title)
- [ ] 2.3 Add test for AskUserQuestion with long question text (title truncation at 80 chars)
