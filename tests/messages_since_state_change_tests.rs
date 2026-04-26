// Integration tests for GET /sessions/:session_id/messages-since-state-change

use botsignal::models::{AppState, Session, State};
use std::io::Write;
use std::sync::{Arc, Mutex};
use tempfile::NamedTempFile;

/// Spin up the daemon on a random port and return the base URL.
async fn start_server(state: AppState) -> String {
    let app = botsignal::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

/// Build a realistic multi-entry JSONL transcript and write it to a NamedTempFile.
/// Returns (file, lines) where `lines` is the ordered vec of serde_json::Value entries.
fn make_transcript() -> (NamedTempFile, Vec<serde_json::Value>) {
    let entries: Vec<serde_json::Value> = vec![
        // uuid-bearing entries
        serde_json::json!({
            "type": "user",
            "uuid": "uuid-0001-user",
            "message": { "role": "user", "content": "What files are here?" }
        }),
        serde_json::json!({
            "type": "assistant",
            "uuid": "uuid-0002-assistant",
            "message": { "role": "assistant", "content": "Let me check." }
        }),
        // anchor: state changed at this message
        serde_json::json!({
            "type": "user",
            "uuid": "uuid-0003-anchor",
            "message": { "role": "user", "content": "Now run ls." }
        }),
        // uuid-less entry (permission-mode) — should appear in post-anchor results
        serde_json::json!({
            "type": "permission-mode",
            "mode": "auto"
        }),
        // uuid-less entry (file-history-snapshot) — should appear in post-anchor results
        serde_json::json!({
            "type": "file-history-snapshot",
            "snapshot": ["/tmp/foo.txt"]
        }),
        // sidechain entry — should appear in post-anchor results
        serde_json::json!({
            "type": "assistant",
            "uuid": "uuid-0006-sidechain",
            "isSidechain": true,
            "message": { "role": "assistant", "content": "side thinking" }
        }),
        // normal post-anchor entry
        serde_json::json!({
            "type": "assistant",
            "uuid": "uuid-0007-assistant",
            "message": { "role": "assistant", "content": "Here is the listing." }
        }),
    ];

    let mut file = NamedTempFile::new().unwrap();
    for entry in &entries {
        writeln!(file, "{}", serde_json::to_string(entry).unwrap()).unwrap();
    }
    (file, entries)
}

// ---------------------------------------------------------------------------
// @spec MSGS-001
// WHEN last_state_change_message_uuid matches a transcript line
// THEN 200 OK, anchor_found: true, messages contains every entry AFTER the
//      anchor in file order (exclusive), including uuid-less and sidechain entries.
// ---------------------------------------------------------------------------
#[tokio::test]
async fn messages_since_state_change_returns_post_anchor_lines() {
    let (file, entries) = make_transcript();
    let transcript_path = file.path().to_str().unwrap().to_string();

    let anchor_uuid = "uuid-0003-anchor";
    // entries after index 2 (the anchor) are indices 3..=6
    let expected_messages = &entries[3..];

    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
    state_inner.sessions.insert(
        "sess-anchor".into(),
        Session {
            session_id: "sess-anchor".into(),
            transcript_path: Some(transcript_path),
            cwd: None,
            permission_mode: None,
            tmux_pane: None,
            terminal_app: None,
            current_state: Some("idle".into()),
            last_lines: None,
            last_updated: None,
            branch: None,
            tmux_session_name: None,
            tmux_window_name: None,
            pinned: false,
            last_state_change_message_uuid: Some(anchor_uuid.into()),
        },
    );
    let state: AppState = Arc::new(Mutex::new(state_inner));

    let base = start_server(state).await;
    let client = reqwest::Client::new();

    let resp = client
        .get(format!("{base}/sessions/sess-anchor/messages-since-state-change"))
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let body: serde_json::Value = resp.json().await.unwrap();

    assert_eq!(
        body["session_id"].as_str(),
        Some("sess-anchor"),
        "response must echo session_id"
    );
    assert_eq!(
        body["anchor_uuid"].as_str(),
        Some(anchor_uuid),
        "anchor_uuid should match the stored anchor"
    );
    assert_eq!(
        body["anchor_found"].as_bool(),
        Some(true),
        "anchor_found must be true when anchor uuid exists in transcript"
    );

    let messages = body["messages"].as_array().expect("messages must be an array");
    assert_eq!(
        messages.len(),
        expected_messages.len(),
        "messages should contain exactly the entries after the anchor"
    );

    // Verify order and content match
    for (i, (actual, expected)) in messages.iter().zip(expected_messages.iter()).enumerate() {
        assert_eq!(actual, expected, "message at index {i} does not match");
    }

    // Explicitly verify uuid-less permission-mode entry is included
    assert!(
        messages.iter().any(|m| m["type"].as_str() == Some("permission-mode")),
        "permission-mode (uuid-less) entry should be included in messages"
    );

    // Explicitly verify uuid-less file-history-snapshot entry is included
    assert!(
        messages.iter().any(|m| m["type"].as_str() == Some("file-history-snapshot")),
        "file-history-snapshot (uuid-less) entry should be included in messages"
    );

    // Explicitly verify sidechain entry is included
    assert!(
        messages
            .iter()
            .any(|m| m.get("isSidechain").and_then(|v| v.as_bool()) == Some(true)),
        "sidechain entry (isSidechain: true) should be included in messages"
    );
}

// ---------------------------------------------------------------------------
// @spec MSGS-001
// WHEN last_state_change_message_uuid is set but absent from the transcript
//      (e.g. transcript rotated)
// THEN 200 OK, anchor_found: false, messages: []
// ---------------------------------------------------------------------------
#[tokio::test]
async fn messages_since_state_change_anchor_not_found_returns_empty() {
    let (file, _entries) = make_transcript();
    let transcript_path = file.path().to_str().unwrap().to_string();

    let missing_uuid = "uuid-does-not-exist-in-transcript";

    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
    state_inner.sessions.insert(
        "sess-missing-anchor".into(),
        Session {
            session_id: "sess-missing-anchor".into(),
            transcript_path: Some(transcript_path),
            cwd: None,
            permission_mode: None,
            tmux_pane: None,
            terminal_app: None,
            current_state: Some("idle".into()),
            last_lines: None,
            last_updated: None,
            branch: None,
            tmux_session_name: None,
            tmux_window_name: None,
            pinned: false,
            last_state_change_message_uuid: Some(missing_uuid.into()),
        },
    );
    let state: AppState = Arc::new(Mutex::new(state_inner));

    let base = start_server(state).await;
    let client = reqwest::Client::new();

    let resp = client
        .get(format!("{base}/sessions/sess-missing-anchor/messages-since-state-change"))
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let body: serde_json::Value = resp.json().await.unwrap();

    assert_eq!(
        body["anchor_found"].as_bool(),
        Some(false),
        "anchor_found must be false when uuid is absent from transcript"
    );
    let messages = body["messages"].as_array().expect("messages must be an array");
    assert!(
        messages.is_empty(),
        "messages must be empty when anchor is not found"
    );
}

// ---------------------------------------------------------------------------
// @spec MSGS-001
// WHEN last_state_change_message_uuid is null (no state change recorded yet)
// THEN 200 OK, anchor_uuid: null, anchor_found: false,
//      messages contains every transcript entry.
// ---------------------------------------------------------------------------
#[tokio::test]
async fn messages_since_state_change_no_anchor_returns_all_messages() {
    let (file, entries) = make_transcript();
    let transcript_path = file.path().to_str().unwrap().to_string();

    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
    state_inner.sessions.insert(
        "sess-no-anchor".into(),
        Session {
            session_id: "sess-no-anchor".into(),
            transcript_path: Some(transcript_path),
            cwd: None,
            permission_mode: None,
            tmux_pane: None,
            terminal_app: None,
            current_state: Some("active".into()),
            last_lines: None,
            last_updated: None,
            branch: None,
            tmux_session_name: None,
            tmux_window_name: None,
            pinned: false,
            last_state_change_message_uuid: None,
        },
    );
    let state: AppState = Arc::new(Mutex::new(state_inner));

    let base = start_server(state).await;
    let client = reqwest::Client::new();

    let resp = client
        .get(format!("{base}/sessions/sess-no-anchor/messages-since-state-change"))
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let body: serde_json::Value = resp.json().await.unwrap();

    assert!(
        body["anchor_uuid"].is_null(),
        "anchor_uuid should be null when no anchor has been recorded"
    );
    assert_eq!(
        body["anchor_found"].as_bool(),
        Some(false),
        "anchor_found must be false when anchor_uuid is null"
    );

    let messages = body["messages"].as_array().expect("messages must be an array");
    assert_eq!(
        messages.len(),
        entries.len(),
        "messages should contain every transcript entry when no anchor is set"
    );
    for (i, (actual, expected)) in messages.iter().zip(entries.iter()).enumerate() {
        assert_eq!(actual, expected, "message at index {i} does not match");
    }
}

// ---------------------------------------------------------------------------
// @spec MSGS-001
// WHEN the requested session_id does not exist
// THEN 404 Not Found
// ---------------------------------------------------------------------------
#[tokio::test]
async fn messages_since_state_change_unknown_session_returns_404() {
    let state: AppState = Arc::new(Mutex::new(State::with_platform(
        botsignal::platform::NoopPlatform,
    )));

    let base = start_server(state).await;
    let client = reqwest::Client::new();

    let resp = client
        .get(format!("{base}/sessions/nonexistent-session-xyz/messages-since-state-change"))
        .send()
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        404,
        "unknown session_id should return 404 Not Found"
    );
}

// ---------------------------------------------------------------------------
// @spec MSGS-001
// WHEN the session is known but the transcript file is missing or unreadable
// THEN 200 OK, anchor_found: false, messages: []
// ---------------------------------------------------------------------------
#[tokio::test]
async fn messages_since_state_change_unreadable_transcript_returns_empty() {
    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
    state_inner.sessions.insert(
        "sess-bad-transcript".into(),
        Session {
            session_id: "sess-bad-transcript".into(),
            transcript_path: Some("/nonexistent/path/transcript.jsonl".into()),
            cwd: None,
            permission_mode: None,
            tmux_pane: None,
            terminal_app: None,
            current_state: Some("idle".into()),
            last_lines: None,
            last_updated: None,
            branch: None,
            tmux_session_name: None,
            tmux_window_name: None,
            pinned: false,
            last_state_change_message_uuid: Some("uuid-0003-anchor".into()),
        },
    );
    let state: AppState = Arc::new(Mutex::new(state_inner));

    let base = start_server(state).await;
    let client = reqwest::Client::new();

    let resp = client
        .get(format!("{base}/sessions/sess-bad-transcript/messages-since-state-change"))
        .send()
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        200,
        "unreadable transcript should still return 200"
    );

    let body: serde_json::Value = resp.json().await.unwrap();

    assert_eq!(
        body["anchor_found"].as_bool(),
        Some(false),
        "anchor_found should be false when transcript is unreadable"
    );
    let messages = body["messages"].as_array().expect("messages must be an array");
    assert!(
        messages.is_empty(),
        "messages must be empty when transcript is unreadable"
    );
}
