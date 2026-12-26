mod common;

use std::io::Write;
use std::sync::{Arc, Mutex};

use botsignal::build_authenticated_router;
use botsignal::models::{AppState, Session, SessionAddRequest, State};
use futures_util::StreamExt;
use tempfile::NamedTempFile;
use tokio::net::TcpListener;
use tokio_tungstenite::connect_async;

const API_KEY: &str = "test-ws-last-lines-key";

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

/// Helper: create a temp transcript file with the given number of messages, each
/// followed by a bookkeeping entry.
/// Returns the NamedTempFile (keeps it alive) and the path as a String.
fn create_transcript_file(num_messages: usize) -> (NamedTempFile, String) {
    let mut file = NamedTempFile::new().unwrap();
    for i in 0..num_messages {
        let line = serde_json::json!({
            "type": "user",
            "index": i,
            "message": {"content": format!("message {i}")},
        });
        writeln!(file, "{}", serde_json::to_string(&line).unwrap()).unwrap();
        writeln!(
            file,
            "{}",
            serde_json::json!({"type": "system", "index": i})
        )
        .unwrap();
    }
    let path = file.path().to_str().unwrap().to_string();
    (file, path)
}

// ---------------------------------------------------------------------------
// Test WebSocket snapshot includes last_lines
// WHEN a WebSocket connection is established with pre-populated sessions
// THEN each session in the snapshot SHALL have a last_lines field
// ---------------------------------------------------------------------------
// @spec WS-015,WS-016,TRANS-002
#[tokio::test]
async fn ws_snapshot_includes_last_lines() {
    // Create a transcript file with 4 messages (fewer than 5)
    let (_file, transcript_path) = create_transcript_file(4);

    // Pre-populate state with a session that has a transcript file
    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
    state_inner.sessions.insert(
        "ws-snapshot-session".into(),
        Session {
            transcript_path: Some(transcript_path),
            cwd: Some("/home/user/project".into()),
            permission_mode: Some("default".into()),
            current_state: Some("active".into()),
            ..common::session("ws-snapshot-session")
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
    assert_eq!(
        json["event"], "snapshot",
        "first message should be a snapshot event"
    );

    // Assert the snapshot contains our session with last_lines
    let claudes = json["data"]["claudes"]
        .as_array()
        .expect("snapshot data should contain a 'claudes' array");
    assert_eq!(
        claudes.len(),
        1,
        "snapshot should contain the pre-populated session"
    );

    let session = &claudes[0];
    assert_eq!(session["session_id"], "ws-snapshot-session");

    // Assert last_lines is present and is an array
    let last_lines = session["last_lines"]
        .as_array()
        .expect("session in snapshot should have last_lines as an array");
    assert_eq!(
        last_lines.len(),
        4,
        "last_lines should contain all 4 messages (fewer than the max of 5)"
    );

    // Verify the content of the lines
    for (i, line) in last_lines.iter().enumerate() {
        assert_eq!(
            line["index"], i as u64,
            "last_lines should contain the messages in order"
        );
    }
}

// ---------------------------------------------------------------------------
// Test WebSocket snapshot omits last_lines for a missing transcript
// WHEN a session's transcript_path points to a non-existent file
// THEN the session in the snapshot SHALL have no last_lines key
// Pins the registry's rule for absent values (REG-003) and the transcript
// reader's missing-file result (TRANS-005).
// ---------------------------------------------------------------------------
// @spec WS-016
#[tokio::test]
async fn ws_snapshot_omits_last_lines_when_the_transcript_is_missing() {
    assert_snapshot_omits_last_lines("/nonexistent/path/transcript.jsonl").await;
}

// A directory opens, but every read of it fails. Pins the transcript reader's
// result for a failed read that found nothing (TRANS-019).
// @spec WS-016
#[cfg(unix)]
#[tokio::test]
async fn ws_snapshot_omits_last_lines_when_the_transcript_cannot_be_read() {
    let dir = tempfile::tempdir().unwrap();
    assert_snapshot_omits_last_lines(dir.path().to_str().unwrap()).await;
}

async fn assert_snapshot_omits_last_lines(transcript_path: &str) {
    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
    state_inner.sessions.insert(
        "missing-transcript".into(),
        Session {
            transcript_path: Some(transcript_path.into()),
            ..common::session("missing-transcript")
        },
    );
    let base_url = spawn_server(Arc::new(Mutex::new(state_inner))).await;

    let (mut ws_stream, _response) = connect_async(ws_url(&base_url)).await.unwrap();
    let json = parse_ws_message(ws_stream.next().await.unwrap().unwrap());

    let session = &json["data"]["claudes"][0];
    assert_eq!(session["session_id"], "missing-transcript");
    assert!(
        session.get("last_lines").is_none(),
        "last_lines should be omitted, got: {session}"
    );
}

// ---------------------------------------------------------------------------
// Test WebSocket session_added event includes last_lines
// WHEN a session is added via POST /session-add with a transcript file
// THEN the session_added event SHALL include last_lines
// ---------------------------------------------------------------------------
// @spec WS-018,WS-022,TRANS-001
#[tokio::test]
async fn ws_session_added_event_includes_last_lines() {
    // Create a transcript file with 6 messages (more than 5, so only last 5 returned)
    let (_file, transcript_path) = create_transcript_file(6);

    let state: AppState = Arc::new(Mutex::new(State::with_platform(
        botsignal::platform::NoopPlatform,
    )));
    let base_url = spawn_server(state).await;
    let client = reqwest::Client::new();

    // Connect via WebSocket
    let (mut ws_stream, _response) = connect_async(ws_url(&base_url))
        .await
        .expect("WebSocket connection should succeed");

    // Read and discard the initial snapshot (empty state)
    let _snapshot = ws_stream
        .next()
        .await
        .expect("should receive snapshot")
        .expect("snapshot should not be an error");

    // Add a session with a transcript file via HTTP
    let resp = client
        .post(format!("{}/session-add", base_url))
        .header("Authorization", format!("Bearer {}", API_KEY))
        .json(&SessionAddRequest {
            transcript_path: Some(transcript_path),
            cwd: Some("/home/user/project".into()),
            permission_mode: Some("default".into()),
            ..common::session_add_request("added-with-transcript")
        })
        .send()
        .await
        .expect("session-add request should complete");
    assert_eq!(resp.status(), 200, "session-add should succeed");

    // Read the next WebSocket message -- should be session_added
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
        json["data"]["session"]["session_id"], "added-with-transcript",
        "session_added event should contain the new session's ID"
    );

    // Assert last_lines is present and is an array with 5 entries (last 5 of 6)
    let last_lines = json["data"]["session"]["last_lines"]
        .as_array()
        .expect("session in session_added event should have last_lines as an array");
    assert_eq!(
        last_lines.len(),
        5,
        "last_lines should contain the last 5 of the transcript's 6 messages"
    );

    // The last 5 messages should have indices 1..=5
    for (i, line) in last_lines.iter().enumerate() {
        assert_eq!(
            line["index"],
            (i + 1) as u64,
            "last_lines should contain the last 5 messages in order"
        );
    }
}
