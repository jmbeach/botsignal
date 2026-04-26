// Integration tests verifying that GET /status includes `last_state_change_message_uuid`
// in each session object.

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

// ---------------------------------------------------------------------------
// @spec SESS-001
// WHEN GET /status is called
// THEN each session in the `claudes` array SHALL include
//      `last_state_change_message_uuid` (may be null).
// ---------------------------------------------------------------------------
#[tokio::test]
async fn status_includes_last_state_change_message_uuid_field() {
    // Build a transcript with a couple of JSONL entries that carry uuids.
    let mut file = NamedTempFile::new().unwrap();
    let anchor_uuid = "aaaabbbb-cccc-dddd-eeee-000000000001";
    let lines: Vec<serde_json::Value> = vec![
        serde_json::json!({
            "type": "user",
            "uuid": "aaaabbbb-cccc-dddd-eeee-000000000001",
            "message": { "role": "user", "content": "hello" }
        }),
        serde_json::json!({
            "type": "assistant",
            "uuid": "aaaabbbb-cccc-dddd-eeee-000000000002",
            "message": { "role": "assistant", "content": "hi" }
        }),
    ];
    for line in &lines {
        writeln!(file, "{}", serde_json::to_string(line).unwrap()).unwrap();
    }
    let transcript_path = file.path().to_str().unwrap().to_string();

    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
    state_inner.sessions.insert(
        "sess-anchor-present".into(),
        Session {
            session_id: "sess-anchor-present".into(),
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
            // This field does not exist yet — the test should fail to compile
            // until the implementation adds `last_state_change_message_uuid` to Session.
            last_state_change_message_uuid: Some(anchor_uuid.into()),
        },
    );
    let state: AppState = Arc::new(Mutex::new(state_inner));

    let base = start_server(state).await;
    let client = reqwest::Client::new();

    let resp = client.get(format!("{base}/status")).send().await.unwrap();
    assert_eq!(resp.status(), 200);

    let body: serde_json::Value = resp.json().await.unwrap();
    let claudes = body["claudes"].as_array().expect("claudes should be an array");
    assert_eq!(claudes.len(), 1);

    // The field must be present in the serialized response (not omitted).
    let session_json = &claudes[0];
    assert!(
        session_json.get("last_state_change_message_uuid").is_some(),
        "GET /status session object must include `last_state_change_message_uuid` key"
    );

    let field = &session_json["last_state_change_message_uuid"];
    assert_eq!(
        field.as_str(),
        Some(anchor_uuid),
        "last_state_change_message_uuid should equal the stored anchor uuid"
    );
}

// ---------------------------------------------------------------------------
// @spec SESS-001
// WHEN a session has no anchor recorded yet (null)
// THEN GET /status SHALL still include the field with a null value.
// ---------------------------------------------------------------------------
#[tokio::test]
async fn status_includes_null_last_state_change_message_uuid_when_unset() {
    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
    state_inner.sessions.insert(
        "sess-anchor-null".into(),
        Session {
            session_id: "sess-anchor-null".into(),
            transcript_path: None,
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

    let resp = client.get(format!("{base}/status")).send().await.unwrap();
    assert_eq!(resp.status(), 200);

    let body: serde_json::Value = resp.json().await.unwrap();
    let claudes = body["claudes"].as_array().expect("claudes should be an array");
    assert_eq!(claudes.len(), 1);

    let session_json = &claudes[0];
    assert!(
        session_json.get("last_state_change_message_uuid").is_some(),
        "GET /status session object must include `last_state_change_message_uuid` even when null"
    );

    assert!(
        session_json["last_state_change_message_uuid"].is_null(),
        "last_state_change_message_uuid should be null when no anchor has been recorded"
    );
}
