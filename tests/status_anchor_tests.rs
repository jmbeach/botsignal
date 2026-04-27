use botsignal::models::{AppState, Session, State};
use std::sync::{Arc, Mutex};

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
// Test: GET /status response includes both anchor fields in each session object
// @spec SESS-001
// ---------------------------------------------------------------------------
#[tokio::test]
async fn status_response_includes_both_anchor_fields() {
    // @spec SESS-001

    // Set up a session with both anchor fields populated.
    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
    state_inner.sessions.insert(
        "sess-with-anchors".into(),
        Session {
            session_id: "sess-with-anchors".into(),
            transcript_path: None,
            cwd: Some("/home/user/project".into()),
            permission_mode: Some("default".into()),
            tmux_pane: None,
            terminal_app: None,
            current_state: Some("active".into()),
            last_lines: None,
            last_updated: None,
            branch: None,
            tmux_session_name: None,
            tmux_window_name: None,
            pinned: false,
            last_state_change_message_uuid: Some("uuid-Z".to_string()),
            prev_state_change_message_uuid: Some("uuid-A".to_string()),
        },
    );
    let state: AppState = Arc::new(Mutex::new(state_inner));

    let base = start_server(state).await;
    let client = reqwest::Client::new();

    let resp = client.get(format!("{base}/status")).send().await.unwrap();
    assert_eq!(resp.status(), 200);

    let body: serde_json::Value = resp.json().await.unwrap();
    let claudes = body["claudes"]
        .as_array()
        .expect("claudes should be an array");
    assert_eq!(claudes.len(), 1);

    let session_obj = &claudes[0];

    // Both keys must be present in the JSON — even if their value is null.
    assert!(
        session_obj.as_object().unwrap().contains_key("last_state_change_message_uuid"),
        "session JSON must contain the key 'last_state_change_message_uuid'"
    );
    assert!(
        session_obj.as_object().unwrap().contains_key("prev_state_change_message_uuid"),
        "session JSON must contain the key 'prev_state_change_message_uuid'"
    );

    // Values should match what we set.
    assert_eq!(
        session_obj["last_state_change_message_uuid"],
        serde_json::Value::String("uuid-Z".to_string()),
        "last_state_change_message_uuid should be 'uuid-Z'"
    );
    assert_eq!(
        session_obj["prev_state_change_message_uuid"],
        serde_json::Value::String("uuid-A".to_string()),
        "prev_state_change_message_uuid should be 'uuid-A'"
    );
}

// ---------------------------------------------------------------------------
// Test: GET /status includes anchor fields even when both are null
// @spec SESS-001
// ---------------------------------------------------------------------------
#[tokio::test]
async fn status_response_includes_anchor_fields_when_null() {
    // @spec SESS-001

    // Set up a session with both anchor fields absent (None).
    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
    state_inner.sessions.insert(
        "sess-null-anchors".into(),
        Session {
            session_id: "sess-null-anchors".into(),
            transcript_path: None,
            cwd: Some("/home/user/project".into()),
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
            last_state_change_message_uuid: None,
            prev_state_change_message_uuid: None,
        },
    );
    let state: AppState = Arc::new(Mutex::new(state_inner));

    let base = start_server(state).await;
    let client = reqwest::Client::new();

    let resp = client.get(format!("{base}/status")).send().await.unwrap();
    assert_eq!(resp.status(), 200);

    let body: serde_json::Value = resp.json().await.unwrap();
    let claudes = body["claudes"]
        .as_array()
        .expect("claudes should be an array");
    assert_eq!(claudes.len(), 1);

    let session_obj = &claudes[0];

    // Both keys must be present even when null — requires #[serde(default)] without
    // skip_serializing_if, so the fields are always emitted in the JSON output.
    assert!(
        session_obj.as_object().unwrap().contains_key("last_state_change_message_uuid"),
        "session JSON must always contain the key 'last_state_change_message_uuid' (even when null)"
    );
    assert!(
        session_obj.as_object().unwrap().contains_key("prev_state_change_message_uuid"),
        "session JSON must always contain the key 'prev_state_change_message_uuid' (even when null)"
    );

    assert!(
        session_obj["last_state_change_message_uuid"].is_null(),
        "last_state_change_message_uuid should serialize as null when None"
    );
    assert!(
        session_obj["prev_state_change_message_uuid"].is_null(),
        "prev_state_change_message_uuid should serialize as null when None"
    );
}
