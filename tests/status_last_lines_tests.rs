mod common;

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
// Test GET /status includes last_lines in response
// WHEN a session has a transcript file with several messages among other entries
// THEN GET /status SHALL include last_lines with the last 5 messages
// ---------------------------------------------------------------------------
// @spec REG-018,TRANS-001
#[tokio::test]
async fn status_includes_last_lines_from_transcript_file() {
    // Create a temp transcript file with 7 messages, each followed by a bookkeeping entry
    let mut file = NamedTempFile::new().unwrap();
    let mut expected_last_5 = Vec::new();
    for i in 0..7 {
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
        if i >= 2 {
            expected_last_5.push(line);
        }
    }
    let transcript_path = file.path().to_str().unwrap().to_string();

    // Create state with a session pointing to the transcript file
    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
    state_inner.sessions.insert(
        "sess-with-transcript".into(),
        Session {
            transcript_path: Some(transcript_path),
            cwd: Some("/home/user/project".into()),
            permission_mode: Some("default".into()),
            current_state: Some("active".into()),
            ..common::session("sess-with-transcript")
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

    let last_lines = claudes[0]["last_lines"]
        .as_array()
        .expect("last_lines should be an array of JSON values");
    assert_eq!(last_lines.len(), 5, "should return the last 5 messages");
    assert_eq!(
        *last_lines, expected_last_5,
        "should contain the last 5 messages in order"
    );
}

// ---------------------------------------------------------------------------
// Test GET /status omits last_lines for missing transcript
// WHEN a session's transcript_path points to a non-existent file
// THEN GET /status SHALL omit the last_lines key for that session
// ---------------------------------------------------------------------------
// @spec REG-019,TRANS-005
#[tokio::test]
async fn status_omits_last_lines_for_missing_transcript() {
    assert_status_omits_last_lines("/nonexistent/path/transcript.jsonl").await;
}

// A directory opens, but every read of it fails.
// @spec REG-019
#[cfg(unix)]
#[tokio::test]
async fn status_omits_last_lines_when_the_transcript_cannot_be_read() {
    let dir = tempfile::tempdir().unwrap();
    assert_status_omits_last_lines(dir.path().to_str().unwrap()).await;
}

async fn assert_status_omits_last_lines(transcript_path: &str) {
    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
    state_inner.sessions.insert(
        "sess-missing-transcript".into(),
        Session {
            transcript_path: Some(transcript_path.into()),
            cwd: Some("/home/user/project".into()),
            current_state: Some("active".into()),
            ..common::session("sess-missing-transcript")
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

    assert!(
        claudes[0].get("last_lines").is_none(),
        "last_lines should be omitted for {transcript_path}"
    );
}
