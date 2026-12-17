use std::sync::{Arc, Mutex};

use botsignal::models::{
    AppState, NotifyRequest, Session, SessionAddRequest, SessionRemoveRequest,
    State, StateUpdateRequest,
};
use botsignal::build_authenticated_router;
use futures_util::StreamExt;
use tokio::net::TcpListener;
use tokio_tungstenite::connect_async;

const API_KEY: &str = "test-ws-streaming-key";

/// Helper: create a fresh AppState with no sessions.
fn empty_state() -> AppState {
    Arc::new(Mutex::new(State::with_platform(botsignal::platform::NoopPlatform)))
}

/// Helper: spawn an authenticated axum server on a random port and return the base URL.
async fn spawn_server(state: AppState) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base_url = format!("http://{}", addr);

    let router = build_authenticated_router(state, API_KEY.to_string());
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });

    base_url
}

/// Convert an http base URL to a ws URL for the /ws endpoint with token auth.
fn ws_url(base_url: &str) -> String {
    let ws_base = base_url.replace("http://", "ws://");
    format!("{}/ws?token={}", ws_base, API_KEY)
}

/// Parse a WebSocket text message as JSON.
fn parse_ws_message(msg: tokio_tungstenite::tungstenite::Message) -> serde_json::Value {
    match msg {
        tokio_tungstenite::tungstenite::Message::Text(text) => {
            serde_json::from_str(&text).expect("WebSocket message should be valid JSON")
        }
        other => panic!("Expected text WebSocket message, got: {:?}", other),
    }
}

// ---------------------------------------------------------------------------
// Scenario: Client receives snapshot on connect (with pre-populated sessions)
// WHEN a WebSocket connection is established to a server with existing sessions
// THEN the first message SHALL be a snapshot containing all current sessions
// ---------------------------------------------------------------------------
// @spec WS-015
#[tokio::test]
async fn client_receives_snapshot_with_pre_populated_sessions() {
    // Pre-populate state with two sessions before starting the server
    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
    state_inner.sessions.insert(
        "session-alpha".into(),
        Session {
            session_id: "session-alpha".into(),
            transcript_path: Some("/tmp/alpha.jsonl".into()),
            cwd: Some("/home/user/project-a".into()),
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
            last_state_change_message_uuid: None,
            prev_state_change_message_uuid: None,
        },
    );
    state_inner.sessions.insert(
        "session-beta".into(),
        Session {
            session_id: "session-beta".into(),
            transcript_path: None,
            cwd: None,
            permission_mode: None,
            tmux_pane: Some("%1".into()),
            terminal_app: Some("iTerm2".into()),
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

    let base_url = spawn_server(state).await;

    // Connect via WebSocket
    let (mut ws_stream, _response) = connect_async(ws_url(&base_url))
        .await
        .expect("WebSocket connection should succeed");

    // Read the initial snapshot message
    let msg = ws_stream
        .next()
        .await
        .expect("should receive a message")
        .expect("message should not be an error");

    let json = parse_ws_message(msg);

    // Assert the event type is "snapshot"
    assert_eq!(json["event"], "snapshot", "first message should be a snapshot event");

    // Assert the snapshot contains both pre-populated sessions
    let claudes = json["data"]["claudes"]
        .as_array()
        .expect("snapshot data should contain a 'claudes' array");
    assert_eq!(claudes.len(), 2, "snapshot should contain both pre-populated sessions");

    // Verify session IDs are present (order may vary)
    let session_ids: Vec<&str> = claudes
        .iter()
        .map(|s| s["session_id"].as_str().expect("session should have session_id"))
        .collect();
    assert!(
        session_ids.contains(&"session-alpha"),
        "snapshot should contain session-alpha"
    );
    assert!(
        session_ids.contains(&"session-beta"),
        "snapshot should contain session-beta"
    );
}

// ---------------------------------------------------------------------------
// Scenario: session_added event sent when POST /session-add is called
// WHEN a session is added via POST /session-add
// THEN all connected WebSocket clients SHALL receive a session_added event
// ---------------------------------------------------------------------------
// @spec WS-003,WS-018
#[tokio::test]
async fn session_added_event_sent_on_session_add() {
    let state = empty_state();
    let base_url = spawn_server(state).await;
    let client = reqwest::Client::new();

    // Connect via WebSocket
    let (mut ws_stream, _response) = connect_async(ws_url(&base_url))
        .await
        .expect("WebSocket connection should succeed");

    // Read and discard the initial snapshot
    let _snapshot = ws_stream
        .next()
        .await
        .expect("should receive snapshot")
        .expect("snapshot should not be an error");

    // Add a session via HTTP
    let resp = client
        .post(format!("{}/session-add", base_url))
        .header("Authorization", format!("Bearer {}", API_KEY))
        .json(&SessionAddRequest {
            session_id: "new-session-1".into(),
            transcript_path: Some("/tmp/new.jsonl".into()),
            cwd: Some("/home/user/project".into()),
            permission_mode: Some("default".into()),
            tmux_pane: None,
            terminal_app: None,
        })
        .send()
        .await
        .expect("session-add request should complete");
    assert_eq!(resp.status(), 200, "session-add should succeed");

    // Read the next WebSocket message — should be session_added
    let msg = ws_stream
        .next()
        .await
        .expect("should receive a session_added event")
        .expect("message should not be an error");

    let json = parse_ws_message(msg);

    assert_eq!(
        json["event"], "session_added",
        "event type should be session_added"
    );
    assert_eq!(
        json["data"]["session"]["session_id"], "new-session-1",
        "session_added event should contain the new session's ID"
    );
}

// ---------------------------------------------------------------------------
// Scenario: session_removed event sent when POST /session-remove is called
// WHEN a session is removed via POST /session-remove
// THEN all connected WebSocket clients SHALL receive a session_removed event
// ---------------------------------------------------------------------------
// @spec WS-004,WS-019
#[tokio::test]
async fn session_removed_event_sent_on_session_remove() {
    let state = empty_state();
    let base_url = spawn_server(state).await;
    let client = reqwest::Client::new();

    // First, add a session so we can remove it
    client
        .post(format!("{}/session-add", base_url))
        .header("Authorization", format!("Bearer {}", API_KEY))
        .json(&SessionAddRequest {
            session_id: "remove-me".into(),
            transcript_path: None,
            cwd: None,
            permission_mode: None,
            tmux_pane: None,
            terminal_app: None,
        })
        .send()
        .await
        .expect("session-add should complete");

    // Connect via WebSocket (after session exists)
    let (mut ws_stream, _response) = connect_async(ws_url(&base_url))
        .await
        .expect("WebSocket connection should succeed");

    // Read and discard the initial snapshot
    let _snapshot = ws_stream
        .next()
        .await
        .expect("should receive snapshot")
        .expect("snapshot should not be an error");

    // Remove the session via HTTP
    let resp = client
        .post(format!("{}/session-remove", base_url))
        .header("Authorization", format!("Bearer {}", API_KEY))
        .json(&SessionRemoveRequest {
            session_id: "remove-me".into(),
        })
        .send()
        .await
        .expect("session-remove request should complete");
    assert_eq!(resp.status(), 200, "session-remove should succeed");

    // Read the next WebSocket message — should be session_removed
    let msg = ws_stream
        .next()
        .await
        .expect("should receive a session_removed event")
        .expect("message should not be an error");

    let json = parse_ws_message(msg);

    assert_eq!(
        json["event"], "session_removed",
        "event type should be session_removed"
    );
    assert_eq!(
        json["data"]["session_id"], "remove-me",
        "session_removed event should contain the removed session's ID"
    );
}

// ---------------------------------------------------------------------------
// Scenario: state_changed event sent when POST /state-update is called
// WHEN a session's state is updated via POST /state-update
// THEN all connected WebSocket clients SHALL receive a state_changed event
// ---------------------------------------------------------------------------
// @spec WS-006,WS-020
#[tokio::test]
async fn state_changed_event_sent_on_state_update() {
    let state = empty_state();
    let base_url = spawn_server(state).await;
    let client = reqwest::Client::new();

    // Add a session first
    client
        .post(format!("{}/session-add", base_url))
        .header("Authorization", format!("Bearer {}", API_KEY))
        .json(&SessionAddRequest {
            session_id: "state-update-test".into(),
            transcript_path: None,
            cwd: None,
            permission_mode: None,
            tmux_pane: None,
            terminal_app: None,
        })
        .send()
        .await
        .expect("session-add should complete");

    // Connect via WebSocket
    let (mut ws_stream, _response) = connect_async(ws_url(&base_url))
        .await
        .expect("WebSocket connection should succeed");

    // Read and discard the initial snapshot
    let _snapshot = ws_stream
        .next()
        .await
        .expect("should receive snapshot")
        .expect("snapshot should not be an error");

    // Update the session state via HTTP
    let resp = client
        .post(format!("{}/state-update", base_url))
        .header("Authorization", format!("Bearer {}", API_KEY))
        .json(&StateUpdateRequest {
            session_id: "state-update-test".into(),
            state: "idle".into(),
        })
        .send()
        .await
        .expect("state-update request should complete");
    assert_eq!(resp.status(), 200, "state-update should succeed");

    // Read the next WebSocket message — should be state_changed
    let msg = ws_stream
        .next()
        .await
        .expect("should receive a state_changed event")
        .expect("message should not be an error");

    let json = parse_ws_message(msg);

    assert_eq!(
        json["event"], "state_changed",
        "event type should be state_changed"
    );
    assert_eq!(
        json["data"]["session_id"], "state-update-test",
        "state_changed event should contain the session ID"
    );
    assert_eq!(
        json["data"]["state"], "idle",
        "state_changed event should contain the new state"
    );
}

// ---------------------------------------------------------------------------
// Scenario: state_changed event sent when POST /notify is called
// WHEN a notification with type "stop" is sent via POST /notify
// THEN all connected WebSocket clients SHALL receive a state_changed event
//   reflecting the session's new state (idle)
// ---------------------------------------------------------------------------
// @spec WS-007,WS-020
#[tokio::test]
async fn state_changed_event_sent_on_notify() {
    let state = empty_state();
    let base_url = spawn_server(state).await;
    let client = reqwest::Client::new();

    // Add a session first (starts as active)
    client
        .post(format!("{}/session-add", base_url))
        .header("Authorization", format!("Bearer {}", API_KEY))
        .json(&SessionAddRequest {
            session_id: "notify-test".into(),
            transcript_path: None,
            cwd: None,
            permission_mode: None,
            tmux_pane: None,
            terminal_app: None,
        })
        .send()
        .await
        .expect("session-add should complete");

    // Connect via WebSocket
    let (mut ws_stream, _response) = connect_async(ws_url(&base_url))
        .await
        .expect("WebSocket connection should succeed");

    // Read and discard the initial snapshot
    let _snapshot = ws_stream
        .next()
        .await
        .expect("should receive snapshot")
        .expect("snapshot should not be an error");

    // Send a stop notification via HTTP (which sets state to idle)
    let resp = client
        .post(format!("{}/notify", base_url))
        .header("Authorization", format!("Bearer {}", API_KEY))
        .json(&NotifyRequest {
            session_id: "notify-test".into(),
            message: "Claude stopped".into(),
            title: "Stopped".into(),
            notification_type: Some("stop".into()),
            tmux_pane: None,
        })
        .send()
        .await
        .expect("notify request should complete");
    assert_eq!(resp.status(), 200, "notify should succeed");

    // Read the next WebSocket message — should be state_changed
    let msg = ws_stream
        .next()
        .await
        .expect("should receive a state_changed event")
        .expect("message should not be an error");

    let json = parse_ws_message(msg);

    assert_eq!(
        json["event"], "state_changed",
        "event type should be state_changed"
    );
    assert_eq!(
        json["data"]["session_id"], "notify-test",
        "state_changed event should contain the session ID"
    );
    assert_eq!(
        json["data"]["state"], "idle",
        "state_changed event should reflect idle state after stop notification"
    );
}
