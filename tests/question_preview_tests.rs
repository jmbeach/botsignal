use botsignal::models::NotifyRequest;

// These tests call `botsignal::build_notify_request`, a function that does
// not yet exist as a public API.  They are intentionally written to fail at
// compile time as part of the TDD red-phase for the question-notification-preview
// feature.

/// cla-u10g: When a PreToolUse/AskUserQuestion payload contains a question,
/// the resulting NotifyRequest title must be "Q: <question>" rather than the
/// hardcoded "Claude has a question".
// @spec CLI-016
#[test]
fn ask_user_question_title_uses_question_preview() {
    let payload = serde_json::json!({
        "hook_event_name": "PreToolUse",
        "session_id": "abc123",
        "tool_name": "AskUserQuestion",
        "tool_input": {
            "question": "What database should we use?"
        }
    });

    let result: Option<NotifyRequest> = botsignal::build_notify_request(&payload);

    let req = result.expect("should return Some(NotifyRequest) for AskUserQuestion payload");
    assert_eq!(
        req.title,
        "Q: What database should we use?",
        "title should be prefixed with 'Q: ' and contain the question text"
    );
    assert_ne!(
        req.title, "Claude has a question",
        "title must not be the hardcoded fallback when question is present"
    );
}

/// cla-8r3e: When a PreToolUse/AskUserQuestion payload is missing
/// `tool_input.question`, the title must fall back to "Claude has a question".
// @spec CLI-017
#[test]
fn ask_user_question_with_missing_question_falls_back_to_default_title() {
    let payload = serde_json::json!({
        "hook_event_name": "PreToolUse",
        "session_id": "abc123",
        "tool_name": "AskUserQuestion",
        "tool_input": {}
    });

    let result: Option<NotifyRequest> = botsignal::build_notify_request(&payload);

    let req = result.expect("should return Some(NotifyRequest) even when question is absent");
    assert_eq!(
        req.title, "Claude has a question",
        "title should fall back to 'Claude has a question' when question field is missing"
    );
}

/// cla-v038: When a PreToolUse/AskUserQuestion payload contains a question
/// longer than 80 characters, the title must be truncated to 80 characters
/// with "..." appended.
// @spec CLI-016,CLI-020
#[test]
fn ask_user_question_with_long_question_truncates_title_to_80_chars() {
    // Construct a question that is clearly longer than 80 characters.
    let long_question = "Which relational database management system would best suit our new analytics \
                          service given the expected query patterns and team expertise?";
    assert!(
        long_question.len() > 80,
        "test setup: question must be longer than 80 chars, got {}",
        long_question.len()
    );

    let payload = serde_json::json!({
        "hook_event_name": "PreToolUse",
        "session_id": "abc123",
        "tool_name": "AskUserQuestion",
        "tool_input": {
            "question": long_question
        }
    });

    let result: Option<NotifyRequest> = botsignal::build_notify_request(&payload);

    let req = result.expect("should return Some(NotifyRequest) for long question payload");

    // The title must not exceed 80 characters.
    assert!(
        req.title.len() <= 80,
        "title length {} exceeds 80 characters: {:?}",
        req.title.len(),
        req.title
    );

    // The title must end with "..." to signal truncation.
    assert!(
        req.title.ends_with("..."),
        "truncated title should end with '...', got: {:?}",
        req.title
    );

    // The title must begin with the "Q: " prefix.
    assert!(
        req.title.starts_with("Q: "),
        "title should start with 'Q: ', got: {:?}",
        req.title
    );

    // The message body should still contain the question (up to 200 chars).
    assert!(
        req.message.starts_with(&long_question[..40]),
        "message body should contain the full question text (truncated to 200 chars), got: {:?}",
        req.message
    );
}
