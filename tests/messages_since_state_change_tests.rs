use botsignal::models::{Session, State};
use serde_json::Value;
use std::io::Write;
use std::sync::{Arc, Mutex};
use tempfile::NamedTempFile;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Write a slice of JSON values as JSONL into a NamedTempFile and return it.
fn write_jsonl(lines: &[Value]) -> NamedTempFile {
    let mut file = NamedTempFile::new().unwrap();
    for line in lines {
        writeln!(file, "{}", serde_json::to_string(line).unwrap()).unwrap();
    }
    file
}

/// Build a minimal Session with the two anchor fields set.
fn make_session(
    id: &str,
    transcript_path: Option<String>,
    prev_state_change_message_uuid: Option<String>,
    last_state_change_message_uuid: Option<String>,
) -> Session {
    Session {
        session_id: id.into(),
        transcript_path,
        cwd: None,
        permission_mode: None,
        tmux_pane: None,
        terminal_app: None,
        current_state: None,
        last_lines: None,
        last_updated: None,
        branch: None,
        tmux_session_name: None,
        tmux_window_name: None,
        pinned: false,
        prev_state_change_message_uuid,
        last_state_change_message_uuid,
    }
}

/// Spin up the server with the given sessions pre-registered and return the
/// base URL.
async fn start_server_with_sessions(sessions: Vec<Session>) -> String {
    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
    for session in sessions {
        state_inner
            .sessions
            .insert(session.session_id.clone(), session);
    }
    let state: botsignal::models::AppState = Arc::new(Mutex::new(state_inner));
    let app = botsignal::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

// ---------------------------------------------------------------------------
// Test 1 — MSGS-001: endpoint reads from prev anchor, not last
// ---------------------------------------------------------------------------

#[tokio::test]
async fn messages_since_reads_prev_anchor_not_last() {
    // @spec MSGS-001, MSGS-002
    //
    // Transcript order of uuid-bearing entries: X, P, M1, M2, L, M3.
    // Session.prev = "uuid-P", Session.last = "uuid-L".
    // Endpoint must return [M1, M2, L, M3] — the four entries after P.

    let entry_x = serde_json::json!({"uuid": "uuid-X", "type": "user", "role": "user"});
    let entry_p = serde_json::json!({"uuid": "uuid-P", "type": "assistant", "role": "assistant"});
    let entry_m1 = serde_json::json!({"uuid": "uuid-M1", "type": "user", "role": "user"});
    let entry_m2 = serde_json::json!({"uuid": "uuid-M2", "type": "assistant", "role": "assistant"});
    let entry_l = serde_json::json!({"uuid": "uuid-L", "type": "user", "role": "user"});
    let entry_m3 = serde_json::json!({"uuid": "uuid-M3", "type": "assistant", "role": "assistant"});

    let transcript = write_jsonl(&[
        entry_x.clone(),
        entry_p.clone(),
        entry_m1.clone(),
        entry_m2.clone(),
        entry_l.clone(),
        entry_m3.clone(),
    ]);

    let session = make_session(
        "sess-001",
        Some(transcript.path().to_str().unwrap().to_string()),
        Some("uuid-P".into()),
        Some("uuid-L".into()),
    );

    let base = start_server_with_sessions(vec![session]).await;
    let client = reqwest::Client::new();
    let resp = client
        .get(format!(
            "{base}/sessions/sess-001/messages-since-state-change"
        ))
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["anchor_uuid"], "uuid-P", "anchor_uuid must be uuid-P");
    assert_eq!(body["anchor_found"], true, "anchor_found must be true");

    let messages: Vec<Value> = serde_json::from_value(body["messages"].clone()).unwrap();
    assert_eq!(
        messages.len(),
        4,
        "expected 4 messages after anchor (M1, M2, L, M3), got: {:?}",
        messages
    );
    assert_eq!(messages[0]["uuid"], "uuid-M1");
    assert_eq!(messages[1]["uuid"], "uuid-M2");
    assert_eq!(messages[2]["uuid"], "uuid-L");
    assert_eq!(messages[3]["uuid"], "uuid-M3");

    // Keep the temp file alive until after the request.
    drop(transcript);
}

// ---------------------------------------------------------------------------
// Test 2 — MSGS-001: triggering message of most recent transition appears in response
// ---------------------------------------------------------------------------

#[tokio::test]
async fn triggering_message_of_most_recent_transition_appears_in_response() {
    // @spec MSGS-001, MSGS-002
    //
    // Two transitions have occurred.
    // prev = uuid-PREV (anchor before first transition)
    // last = uuid-TRIGGER (the message that triggered the second transition)
    // Transcript: prev_msg, in_between, trigger_msg (=last), post_trigger_msg.
    // Response MUST include trigger_msg — it is not excluded.

    let prev_msg =
        serde_json::json!({"uuid": "uuid-PREV", "type": "user", "role": "user"});
    let in_between =
        serde_json::json!({"uuid": "uuid-BETWEEN", "type": "assistant", "role": "assistant"});
    let trigger_msg =
        serde_json::json!({"uuid": "uuid-TRIGGER", "type": "assistant", "role": "assistant"});
    let post_trigger_msg =
        serde_json::json!({"uuid": "uuid-POST", "type": "system", "role": "system"});

    let transcript = write_jsonl(&[
        prev_msg.clone(),
        in_between.clone(),
        trigger_msg.clone(),
        post_trigger_msg.clone(),
    ]);

    let session = make_session(
        "sess-002",
        Some(transcript.path().to_str().unwrap().to_string()),
        Some("uuid-PREV".into()),
        Some("uuid-TRIGGER".into()),
    );

    let base = start_server_with_sessions(vec![session]).await;
    let client = reqwest::Client::new();
    let resp = client
        .get(format!(
            "{base}/sessions/sess-002/messages-since-state-change"
        ))
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["anchor_found"], true);

    let messages: Vec<Value> = serde_json::from_value(body["messages"].clone()).unwrap();

    let uuids: Vec<&str> = messages
        .iter()
        .filter_map(|m| m["uuid"].as_str())
        .collect();

    assert!(
        uuids.contains(&"uuid-TRIGGER"),
        "trigger message (uuid-TRIGGER) must appear in response, got uuids: {:?}",
        uuids
    );

    drop(transcript);
}

// ---------------------------------------------------------------------------
// Test 3 — MSGS-001: response includes entries appended after most recent transition
// ---------------------------------------------------------------------------

#[tokio::test]
async fn response_includes_entries_appended_after_most_recent_transition() {
    // @spec MSGS-001, MSGS-002
    //
    // Same two-transition scenario as test 2, but with extra lines appended
    // AFTER the trigger (e.g. a system away_summary entry).
    // Those post-transition entries must also appear in the response.

    let prev_msg =
        serde_json::json!({"uuid": "uuid-PREV2", "type": "user", "role": "user"});
    let trigger_msg =
        serde_json::json!({"uuid": "uuid-TRIGGER2", "type": "assistant", "role": "assistant"});
    let away_summary = serde_json::json!({
        "type": "system",
        "subtype": "away_summary",
        "content": "session went idle"
    });

    let transcript = write_jsonl(&[prev_msg.clone(), trigger_msg.clone(), away_summary.clone()]);

    let session = make_session(
        "sess-003",
        Some(transcript.path().to_str().unwrap().to_string()),
        Some("uuid-PREV2".into()),
        Some("uuid-TRIGGER2".into()),
    );

    let base = start_server_with_sessions(vec![session]).await;
    let client = reqwest::Client::new();
    let resp = client
        .get(format!(
            "{base}/sessions/sess-003/messages-since-state-change"
        ))
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["anchor_found"], true);

    let messages: Vec<Value> = serde_json::from_value(body["messages"].clone()).unwrap();
    assert_eq!(
        messages.len(),
        2,
        "expected trigger_msg and away_summary (2 entries), got: {:?}",
        messages
    );
    assert_eq!(messages[0]["uuid"], "uuid-TRIGGER2");
    assert_eq!(messages[1]["subtype"], "away_summary");

    drop(transcript);
}

// ---------------------------------------------------------------------------
// Test 4 — MSGS-001: anchor not found in transcript returns empty + anchor_found false
// ---------------------------------------------------------------------------

#[tokio::test]
async fn anchor_not_found_returns_empty_and_anchor_found_false() {
    // @spec MSGS-001
    //
    // Session.prev = "uuid-MISSING" but no transcript line has that uuid.
    // Response: 200, anchor_found = false, messages = [].

    let entry_a = serde_json::json!({"uuid": "uuid-A", "type": "user"});
    let entry_b = serde_json::json!({"uuid": "uuid-B", "type": "assistant"});
    let transcript = write_jsonl(&[entry_a, entry_b]);

    let session = make_session(
        "sess-004",
        Some(transcript.path().to_str().unwrap().to_string()),
        Some("uuid-MISSING".into()),
        None,
    );

    let base = start_server_with_sessions(vec![session]).await;
    let client = reqwest::Client::new();
    let resp = client
        .get(format!(
            "{base}/sessions/sess-004/messages-since-state-change"
        ))
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["anchor_found"], false, "anchor_found must be false");

    let messages: Vec<Value> = serde_json::from_value(body["messages"].clone()).unwrap();
    assert!(
        messages.is_empty(),
        "messages must be empty when anchor is not found, got: {:?}",
        messages
    );

    drop(transcript);
}

// ---------------------------------------------------------------------------
// Test 5 — MSGS-001: prev=None returns all transcript entries with anchor_found false
// ---------------------------------------------------------------------------

#[tokio::test]
async fn prev_none_returns_all_entries_with_anchor_found_false() {
    // @spec MSGS-001
    //
    // Session.prev = None (fewer than two real state transitions observed).
    // Response: 200, anchor_uuid = null, anchor_found = false,
    // messages = all N entries in file order.

    let entry1 = serde_json::json!({"uuid": "uuid-1", "type": "user"});
    let entry2 = serde_json::json!({"type": "permission-mode", "mode": "default"}); // no uuid
    let entry3 = serde_json::json!({"uuid": "uuid-3", "type": "assistant"});

    let transcript = write_jsonl(&[entry1.clone(), entry2.clone(), entry3.clone()]);

    let session = make_session(
        "sess-005",
        Some(transcript.path().to_str().unwrap().to_string()),
        None,
        None,
    );

    let base = start_server_with_sessions(vec![session]).await;
    let client = reqwest::Client::new();
    let resp = client
        .get(format!(
            "{base}/sessions/sess-005/messages-since-state-change"
        ))
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["anchor_uuid"], Value::Null, "anchor_uuid must be null");
    assert_eq!(body["anchor_found"], false, "anchor_found must be false");

    let messages: Vec<Value> = serde_json::from_value(body["messages"].clone()).unwrap();
    assert_eq!(
        messages.len(),
        3,
        "all 3 transcript entries should be returned, got: {:?}",
        messages
    );

    drop(transcript);
}

// ---------------------------------------------------------------------------
// Test 6 — MSGS-001: unknown session returns 404
// ---------------------------------------------------------------------------

#[tokio::test]
async fn unknown_session_returns_404() {
    // @spec MSGS-001

    let base = start_server_with_sessions(vec![]).await;
    let client = reqwest::Client::new();
    let resp = client
        .get(format!(
            "{base}/sessions/does-not-exist/messages-since-state-change"
        ))
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 404);
}

// ---------------------------------------------------------------------------
// Test 7 — MSGS-001: transcript unreadable returns empty + anchor_found false
// ---------------------------------------------------------------------------

#[tokio::test]
async fn transcript_unreadable_returns_empty_and_anchor_found_false() {
    // @spec MSGS-001
    //
    // Session.transcript_path points to a nonexistent file.
    // Response: 200, anchor_found = false, messages = [].

    let session = make_session(
        "sess-007",
        Some("/nonexistent/path/file.jsonl".into()),
        Some("uuid-ANY".into()),
        None,
    );

    let base = start_server_with_sessions(vec![session]).await;
    let client = reqwest::Client::new();
    let resp = client
        .get(format!(
            "{base}/sessions/sess-007/messages-since-state-change"
        ))
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["anchor_found"], false, "anchor_found must be false");

    let messages: Vec<Value> = serde_json::from_value(body["messages"].clone()).unwrap();
    assert!(
        messages.is_empty(),
        "messages must be empty when transcript is unreadable, got: {:?}",
        messages
    );
}

// ---------------------------------------------------------------------------
// Test 8 — MSGS-001: response includes uuid-less and isSidechain entries
// ---------------------------------------------------------------------------

#[tokio::test]
async fn response_includes_uuid_less_and_is_sidechain_entries() {
    // @spec MSGS-001, MSGS-003
    //
    // After the prev anchor the transcript contains:
    //   - a uuid-bearing user line
    //   - a permission-mode line (no uuid)
    //   - a file-history-snapshot line (no uuid)
    //   - an entry with isSidechain: true
    //
    // All four must appear in messages, in file order.

    let anchor_entry =
        serde_json::json!({"uuid": "uuid-ANCHOR", "type": "user", "role": "user"});
    let uuid_entry =
        serde_json::json!({"uuid": "uuid-USER", "type": "user", "role": "user", "content": "hello"});
    let permission_entry = serde_json::json!({"type": "permission-mode", "mode": "bypassPermissions"});
    let snapshot_entry = serde_json::json!({"type": "file-history-snapshot", "files": []});
    let sidechain_entry = serde_json::json!({
        "uuid": "uuid-SIDE",
        "type": "assistant",
        "isSidechain": true,
        "role": "assistant"
    });

    let transcript = write_jsonl(&[
        anchor_entry.clone(),
        uuid_entry.clone(),
        permission_entry.clone(),
        snapshot_entry.clone(),
        sidechain_entry.clone(),
    ]);

    let session = make_session(
        "sess-008",
        Some(transcript.path().to_str().unwrap().to_string()),
        Some("uuid-ANCHOR".into()),
        None,
    );

    let base = start_server_with_sessions(vec![session]).await;
    let client = reqwest::Client::new();
    let resp = client
        .get(format!(
            "{base}/sessions/sess-008/messages-since-state-change"
        ))
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["anchor_found"], true);

    let messages: Vec<Value> = serde_json::from_value(body["messages"].clone()).unwrap();
    assert_eq!(
        messages.len(),
        4,
        "all 4 post-anchor entries must be returned (uuid, permission-mode, snapshot, sidechain), got: {:?}",
        messages
    );

    // File order
    assert_eq!(messages[0]["uuid"], "uuid-USER");
    assert_eq!(messages[1]["type"], "permission-mode");
    assert_eq!(messages[2]["type"], "file-history-snapshot");
    assert_eq!(messages[3]["isSidechain"], true);

    drop(transcript);
}
