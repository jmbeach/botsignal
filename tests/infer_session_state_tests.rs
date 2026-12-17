use botsignal::process_discovery::infer_session_state;
use std::fs;

// ---------------------------------------------------------------------------
// infer_session_state returns "idle" for assistant with stop_reason "end_turn"
// ---------------------------------------------------------------------------

// @spec SESS-012
#[test]
fn infer_session_state_returns_idle_for_assistant_end_turn() {
    let tmp = std::env::temp_dir().join(format!(
        "botsignal_test_iss_idle_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let jsonl_path = tmp.join("session.jsonl");
    let lines = vec![
        serde_json::json!({"type": "user", "message": {"content": "hello"}, "permissionMode": "default"}),
        serde_json::json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "Hi there!"}], "stop_reason": "end_turn"}}),
    ];
    let content: String = lines
        .iter()
        .map(|l| serde_json::to_string(l).unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&jsonl_path, content).unwrap();

    let result = infer_session_state(jsonl_path.to_str().unwrap());

    assert_eq!(
        result, "idle",
        "should return idle when last entry is assistant with stop_reason end_turn"
    );

    let _ = fs::remove_dir_all(&tmp);
}

// ---------------------------------------------------------------------------
// infer_session_state returns "active" for user message
// ---------------------------------------------------------------------------

// @spec SESS-013
#[test]
fn infer_session_state_returns_active_for_user_message() {
    let tmp = std::env::temp_dir().join(format!(
        "botsignal_test_iss_user_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let jsonl_path = tmp.join("session.jsonl");
    let lines = vec![
        serde_json::json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "Hi!"}], "stop_reason": "end_turn"}}),
        serde_json::json!({"type": "user", "message": {"content": "do something"}, "permissionMode": "default"}),
    ];
    let content: String = lines
        .iter()
        .map(|l| serde_json::to_string(l).unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&jsonl_path, content).unwrap();

    let result = infer_session_state(jsonl_path.to_str().unwrap());

    assert_eq!(
        result, "active",
        "should return active when last entry is a user message"
    );

    let _ = fs::remove_dir_all(&tmp);
}

// ---------------------------------------------------------------------------
// infer_session_state returns "active" for assistant without end_turn
// ---------------------------------------------------------------------------

// @spec SESS-015, SESS-013
#[test]
fn infer_session_state_returns_active_for_assistant_without_end_turn() {
    let tmp = std::env::temp_dir().join(format!(
        "botsignal_test_iss_streaming_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let jsonl_path = tmp.join("session.jsonl");
    let lines = vec![
        serde_json::json!({"type": "user", "message": {"content": "hello"}, "permissionMode": "default"}),
        serde_json::json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "Working on it..."}], "stop_reason": null}}),
    ];
    let content: String = lines
        .iter()
        .map(|l| serde_json::to_string(l).unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&jsonl_path, content).unwrap();

    let result = infer_session_state(jsonl_path.to_str().unwrap());

    assert_eq!(
        result, "active",
        "should return active when last entry is assistant without end_turn"
    );

    let _ = fs::remove_dir_all(&tmp);
}

// ---------------------------------------------------------------------------
// infer_session_state returns "waiting_for_permission" for pending tool use
// (not AskUserQuestion)
// ---------------------------------------------------------------------------

// @spec SESS-014
#[test]
fn infer_session_state_returns_waiting_for_permission_for_pending_tool_use() {
    let tmp = std::env::temp_dir().join(format!(
        "botsignal_test_iss_perm_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let jsonl_path = tmp.join("session.jsonl");
    let lines = vec![
        serde_json::json!({"type": "user", "message": {"content": "edit the file"}, "permissionMode": "default"}),
        serde_json::json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": "tool_1", "name": "Edit", "input": {"path": "foo.rs"}}], "stop_reason": "tool_use"}}),
    ];
    let content: String = lines
        .iter()
        .map(|l| serde_json::to_string(l).unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&jsonl_path, content).unwrap();

    let result = infer_session_state(jsonl_path.to_str().unwrap());

    assert_eq!(
        result, "waiting_for_permission",
        "should return waiting_for_permission when last entry has pending tool use (not AskUserQuestion)"
    );

    let _ = fs::remove_dir_all(&tmp);
}

// ---------------------------------------------------------------------------
// infer_session_state returns "waiting_for_user" for AskUserQuestion tool use
// ---------------------------------------------------------------------------

// @spec SESS-014
#[test]
fn infer_session_state_returns_waiting_for_user_for_ask_user_question() {
    let tmp = std::env::temp_dir().join(format!(
        "botsignal_test_iss_askuser_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let jsonl_path = tmp.join("session.jsonl");
    let lines = vec![
        serde_json::json!({"type": "user", "message": {"content": "help me"}, "permissionMode": "default"}),
        serde_json::json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "id": "tool_2", "name": "AskUserQuestion", "input": {"question": "What do you want?"}}], "stop_reason": "tool_use"}}),
    ];
    let content: String = lines
        .iter()
        .map(|l| serde_json::to_string(l).unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&jsonl_path, content).unwrap();

    let result = infer_session_state(jsonl_path.to_str().unwrap());

    assert_eq!(
        result, "waiting_for_user",
        "should return waiting_for_user when last entry has AskUserQuestion tool use"
    );

    let _ = fs::remove_dir_all(&tmp);
}

// ---------------------------------------------------------------------------
// infer_session_state returns "idle" for assistant with stop_reason "stop_sequence"
// (e.g. API errors, interrupts that produce synthetic messages)
// ---------------------------------------------------------------------------

// @spec SESS-012
#[test]
fn infer_session_state_returns_idle_for_assistant_stop_sequence() {
    let tmp = std::env::temp_dir().join(format!(
        "botsignal_test_iss_stopseq_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let jsonl_path = tmp.join("session.jsonl");
    let lines = vec![
        serde_json::json!({"type": "user", "message": {"content": "hello"}, "permissionMode": "default"}),
        serde_json::json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "API Error: Unable to connect"}], "stop_reason": "stop_sequence"}}),
    ];
    let content: String = lines
        .iter()
        .map(|l| serde_json::to_string(l).unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&jsonl_path, content).unwrap();

    let result = infer_session_state(jsonl_path.to_str().unwrap());

    assert_eq!(
        result, "idle",
        "should return idle when last entry is assistant with stop_reason stop_sequence"
    );

    let _ = fs::remove_dir_all(&tmp);
}

// ---------------------------------------------------------------------------
// infer_session_state skips assistant messages with no stop_reason (streaming)
// and finds the real end_turn behind them
// ---------------------------------------------------------------------------

// @spec SESS-015, SESS-012
#[test]
fn infer_session_state_skips_assistant_with_no_stop_reason() {
    let tmp = std::env::temp_dir().join(format!(
        "botsignal_test_iss_nostop_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let jsonl_path = tmp.join("session.jsonl");
    let lines = vec![
        serde_json::json!({"type": "user", "message": {"content": "hello"}, "permissionMode": "default"}),
        serde_json::json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "Done."}], "stop_reason": "end_turn"}}),
        serde_json::json!({"type": "system", "subtype": "stop_hook_summary"}),
        // Streaming/partial assistant message with no stop_reason (null)
        serde_json::json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "partial"}], "stop_reason": null}}),
    ];
    let content: String = lines
        .iter()
        .map(|l| serde_json::to_string(l).unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&jsonl_path, content).unwrap();

    let result = infer_session_state(jsonl_path.to_str().unwrap());

    assert_eq!(
        result, "idle",
        "should skip assistant with null stop_reason and find end_turn"
    );

    let _ = fs::remove_dir_all(&tmp);
}

// ---------------------------------------------------------------------------
// infer_session_state returns "active" for empty file
// ---------------------------------------------------------------------------

// @spec SESS-017
#[test]
fn infer_session_state_returns_active_for_empty_file() {
    let tmp = std::env::temp_dir().join(format!(
        "botsignal_test_iss_empty_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let jsonl_path = tmp.join("session.jsonl");
    fs::write(&jsonl_path, "").unwrap();

    let result = infer_session_state(jsonl_path.to_str().unwrap());

    assert_eq!(
        result, "active",
        "should return active as fallback for empty file"
    );

    let _ = fs::remove_dir_all(&tmp);
}

// ---------------------------------------------------------------------------
// infer_session_state returns "active" for missing/nonexistent file
// ---------------------------------------------------------------------------

// @spec SESS-017
#[test]
fn infer_session_state_returns_active_for_missing_file() {
    let result = infer_session_state("/nonexistent/path/session.jsonl");

    assert_eq!(
        result, "active",
        "should return active as fallback for nonexistent file"
    );
}

// ---------------------------------------------------------------------------
// infer_session_state returns "active" for all malformed JSON lines
// ---------------------------------------------------------------------------

// @spec SESS-017
#[test]
fn infer_session_state_returns_active_for_all_malformed_lines() {
    let tmp = std::env::temp_dir().join(format!(
        "botsignal_test_iss_malformed_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let jsonl_path = tmp.join("session.jsonl");
    let content = "not valid json\n{{broken line}}\nalso not json\n";
    fs::write(&jsonl_path, content).unwrap();

    let result = infer_session_state(jsonl_path.to_str().unwrap());

    assert_eq!(
        result, "active",
        "should return active as fallback when all lines are malformed JSON"
    );

    let _ = fs::remove_dir_all(&tmp);
}

// ---------------------------------------------------------------------------
// infer_session_state reads efficiently from end of large file
// (1000+ lines, last is assistant end_turn, returns idle)
// ---------------------------------------------------------------------------

// @spec TRANS-012
#[test]
fn infer_session_state_handles_large_file_efficiently() {
    let tmp = std::env::temp_dir().join(format!(
        "botsignal_test_iss_large_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let jsonl_path = tmp.join("session.jsonl");

    // Build a large transcript with 1000+ lines
    let mut lines_vec: Vec<String> = Vec::with_capacity(1002);
    for i in 0..500 {
        let user_line = serde_json::json!({"type": "user", "message": {"content": format!("message {}", i)}, "permissionMode": "default"});
        let assistant_line = serde_json::json!({"type": "assistant", "message": {"content": [{"type": "text", "text": format!("response {}", i)}], "stop_reason": "end_turn"}});
        lines_vec.push(serde_json::to_string(&user_line).unwrap());
        lines_vec.push(serde_json::to_string(&assistant_line).unwrap());
    }
    // Add final pair — last entry is assistant with end_turn
    let final_user = serde_json::json!({"type": "user", "message": {"content": "final question"}, "permissionMode": "default"});
    let final_assistant = serde_json::json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "final answer"}], "stop_reason": "end_turn"}});
    lines_vec.push(serde_json::to_string(&final_user).unwrap());
    lines_vec.push(serde_json::to_string(&final_assistant).unwrap());

    let content = lines_vec.join("\n");
    fs::write(&jsonl_path, content).unwrap();

    let result = infer_session_state(jsonl_path.to_str().unwrap());

    assert_eq!(
        result, "idle",
        "should return idle for large file where last entry is assistant with end_turn"
    );

    let _ = fs::remove_dir_all(&tmp);
}

// ---------------------------------------------------------------------------
// infer_session_state skips meta user entries (isMeta: true)
// ---------------------------------------------------------------------------

// @spec SESS-016
#[test]
fn infer_session_state_skips_meta_entries() {
    let tmp = std::env::temp_dir().join(format!(
        "botsignal_test_iss_meta_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let jsonl_path = tmp.join("session.jsonl");
    let lines = vec![
        serde_json::json!({"type": "user", "message": {"content": "hello"}, "permissionMode": "default"}),
        serde_json::json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "Done."}], "stop_reason": "end_turn"}}),
        serde_json::json!({"type": "user", "isMeta": true, "message": {"content": "<local-command-caveat>Caveat: ...</local-command-caveat>"}}),
    ];
    let content: String = lines
        .iter()
        .map(|l| serde_json::to_string(l).unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&jsonl_path, content).unwrap();

    let result = infer_session_state(jsonl_path.to_str().unwrap());

    assert_eq!(
        result, "idle",
        "should skip isMeta user entries and find the idle assistant behind them"
    );

    let _ = fs::remove_dir_all(&tmp);
}

// ---------------------------------------------------------------------------
// infer_session_state returns idle when /exit command entries follow idle assistant
// ---------------------------------------------------------------------------

// @spec SESS-016, SESS-015
#[test]
fn infer_session_state_returns_idle_when_exit_command_follows_idle_assistant() {
    let tmp = std::env::temp_dir().join(format!(
        "botsignal_test_iss_exit_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let jsonl_path = tmp.join("session.jsonl");
    let lines = vec![
        serde_json::json!({"type": "user", "message": {"content": "hello"}, "permissionMode": "default"}),
        serde_json::json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "No response requested."}], "stop_reason": "stop_sequence"}}),
        serde_json::json!({"type": "progress", "data": {"hookEvent": "SessionStart", "hookName": "SessionStart:resume", "type": "hook_progress"}}),
        serde_json::json!({"type": "user", "isMeta": true, "message": {"content": "<local-command-caveat>Caveat: The messages below were generated by the user while running local commands.</local-command-caveat>"}}),
        serde_json::json!({"type": "user", "message": {"content": "<command-name>/exit</command-name>\n            <command-message>exit</command-message>\n            <command-args></command-args>"}}),
        serde_json::json!({"type": "user", "message": {"content": "<local-command-stdout>Bye!</local-command-stdout>"}}),
    ];
    let content: String = lines
        .iter()
        .map(|l| serde_json::to_string(l).unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&jsonl_path, content).unwrap();

    let result = infer_session_state(jsonl_path.to_str().unwrap());

    assert_eq!(
        result, "idle",
        "should skip /exit command entries and meta entries, returning idle for the assistant behind them"
    );

    let _ = fs::remove_dir_all(&tmp);
}

// ---------------------------------------------------------------------------
// infer_session_state returns "idle" for user entry with array-format interrupt content
// @spec SESS-004
// ---------------------------------------------------------------------------

#[test]
fn infer_session_state_returns_idle_for_array_format_interrupt_entry() {
    let tmp = std::env::temp_dir().join(format!(
        "botsignal_test_iss_interrupt_array_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let jsonl_path = tmp.join("session.jsonl");
    let lines = vec![
        serde_json::json!({"type": "user", "message": {"content": "do something"}, "permissionMode": "default"}),
        serde_json::json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "Working on it..."}], "stop_reason": null}}),
        serde_json::json!({"type": "user", "message": {"content": [{"type": "text", "text": "[Request interrupted by user]"}]}, "permissionMode": "default"}),
    ];
    let content: String = lines
        .iter()
        .map(|l| serde_json::to_string(l).unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&jsonl_path, content).unwrap();

    let result = infer_session_state(jsonl_path.to_str().unwrap());

    assert_eq!(
        result, "idle",
        "should return idle when last meaningful entry is a user message with array-format interrupt content"
    );

    let _ = fs::remove_dir_all(&tmp);
}

// ---------------------------------------------------------------------------
// infer_session_state returns "idle" for user entry with string-format interrupt content
// @spec SESS-004
// ---------------------------------------------------------------------------

#[test]
fn infer_session_state_returns_idle_for_string_format_interrupt_entry() {
    let tmp = std::env::temp_dir().join(format!(
        "botsignal_test_iss_interrupt_string_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let jsonl_path = tmp.join("session.jsonl");
    let lines = vec![
        serde_json::json!({"type": "user", "message": {"content": "do something"}, "permissionMode": "default"}),
        serde_json::json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "Working on it..."}], "stop_reason": null}}),
        serde_json::json!({"type": "user", "message": {"content": "[Request interrupted by user]"}, "permissionMode": "default"}),
    ];
    let content: String = lines
        .iter()
        .map(|l| serde_json::to_string(l).unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&jsonl_path, content).unwrap();

    let result = infer_session_state(jsonl_path.to_str().unwrap());

    assert_eq!(
        result, "idle",
        "should return idle when last meaningful entry is a user message with string-format interrupt content"
    );

    let _ = fs::remove_dir_all(&tmp);
}

// ---------------------------------------------------------------------------
// infer_session_state returns "idle" when interrupt entry is followed by
// non-meaningful entries like file-history-snapshot
// @spec SESS-004, SESS-015
// ---------------------------------------------------------------------------

#[test]
fn infer_session_state_returns_idle_for_interrupt_followed_by_non_meaningful_entries() {
    let tmp = std::env::temp_dir().join(format!(
        "botsignal_test_iss_interrupt_nonmeaningful_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let jsonl_path = tmp.join("session.jsonl");
    let lines = vec![
        serde_json::json!({"type": "user", "message": {"content": "do something"}, "permissionMode": "default"}),
        serde_json::json!({"type": "assistant", "message": {"content": [{"type": "text", "text": "Working on it..."}], "stop_reason": null}}),
        serde_json::json!({"type": "user", "message": {"content": [{"type": "text", "text": "[Request interrupted by user]"}]}, "permissionMode": "default"}),
        serde_json::json!({"type": "file-history-snapshot", "data": {"files": []}}),
    ];
    let content: String = lines
        .iter()
        .map(|l| serde_json::to_string(l).unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&jsonl_path, content).unwrap();

    let result = infer_session_state(jsonl_path.to_str().unwrap());

    assert_eq!(
        result, "idle",
        "should return idle when interrupt entry is followed only by non-meaningful entries like file-history-snapshot"
    );

    let _ = fs::remove_dir_all(&tmp);
}
