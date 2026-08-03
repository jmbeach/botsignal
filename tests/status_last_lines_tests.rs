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
// WHEN a session has a transcript file with several JSON lines
// THEN GET /status SHALL include last_lines with up to 5 parsed JSON values
// ---------------------------------------------------------------------------
// @spec REG-018,TRANS-001
#[tokio::test]
async fn status_includes_last_lines_from_transcript_file() {
    // Create a temp transcript file with 7 JSON lines
    let mut file = NamedTempFile::new().unwrap();
    let mut expected_last_5 = Vec::new();
    for i in 0..7 {
        let line = serde_json::json!({"index": i, "message": format!("line {}", i)});
        writeln!(file, "{}", serde_json::to_string(&line).unwrap()).unwrap();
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
            session_id: "sess-with-transcript".into(),
            transcript_path: Some(transcript_path),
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
    let claudes = body["claudes"].as_array().expect("claudes should be an array");
    assert_eq!(claudes.len(), 1);

    let last_lines = claudes[0]["last_lines"]
        .as_array()
        .expect("last_lines should be an array of JSON values");
    assert_eq!(last_lines.len(), 5, "should return the last 5 lines");
    assert_eq!(*last_lines, expected_last_5, "should contain the last 5 JSON lines in order");
}

// ---------------------------------------------------------------------------
// Test GET /status returns null last_lines for missing transcript
// WHEN a session's transcript_path points to a non-existent file
// THEN GET /status SHALL return last_lines as null for that session
// ---------------------------------------------------------------------------
// @spec REG-019,TRANS-005
#[tokio::test]
async fn status_returns_null_last_lines_for_missing_transcript() {
    // Create state with a session whose transcript_path does not exist
    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
    state_inner.sessions.insert(
        "sess-missing-transcript".into(),
        Session {
            session_id: "sess-missing-transcript".into(),
            transcript_path: Some("/nonexistent/path/transcript.jsonl".into()),
            cwd: Some("/home/user/project".into()),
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
            prev_state_change_message_uuid: None,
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

    assert!(
        claudes[0]["last_lines"].is_null(),
        "last_lines should be null when transcript file does not exist"
    );
}
