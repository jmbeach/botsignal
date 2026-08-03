// Integration tests for /status response with context fields

use botsignal::models::{
    AppState, SessionAddRequest, State, StatusResponse,
};
use std::process::Command;
use std::sync::{Arc, Mutex};
use tempfile::TempDir;

/// Spin up the daemon on a random port and return the base URL.
async fn start_server() -> String {
    let state: AppState = Arc::new(Mutex::new(State::with_platform(botsignal::platform::NoopPlatform)));
    let app = botsignal::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

// @spec REG-008,REG-009
#[tokio::test]
async fn status_includes_context_fields_when_present() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path();

    // Initialize a git repo with a commit
    Command::new("git")
        .args(["init"])
        .current_dir(dir)
        .output()
        .expect("git init failed");
    Command::new("git")
        .args(["config", "user.email", "test@test.com"])
        .current_dir(dir)
        .output()
        .unwrap();
    Command::new("git")
        .args(["config", "user.name", "Test"])
        .current_dir(dir)
        .output()
        .unwrap();

    std::fs::write(dir.join("file.txt"), "content").unwrap();
    Command::new("git")
        .args(["add", "."])
        .current_dir(dir)
        .output()
        .unwrap();
    Command::new("git")
        .args(["commit", "-m", "init"])
        .current_dir(dir)
        .output()
        .unwrap();

    let base = start_server().await;
    let client = reqwest::Client::new();

    client
        .post(format!("{base}/session-add"))
        .json(&SessionAddRequest {
            session_id: "sess-status-ctx".into(),
            transcript_path: None,
            cwd: Some(dir.to_str().unwrap().into()),
            permission_mode: None,
            tmux_pane: None,
            terminal_app: None,
        })
        .send()
        .await
        .unwrap();

    let status: StatusResponse = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    assert_eq!(status.claudes.len(), 1);
    let session = &status.claudes[0];

    // branch should be populated from git repo
    assert!(
        session.branch.is_some(),
        "GET /status should include branch when session has a git cwd"
    );

    // tmux fields should be None since no tmux_pane was provided
    assert!(
        session.tmux_session_name.is_none(),
        "tmux_session_name should be None when no tmux_pane provided"
    );
    assert!(
        session.tmux_window_name.is_none(),
        "tmux_window_name should be None when no tmux_pane provided"
    );
}

// @spec REG-003
#[tokio::test]
async fn status_omits_context_fields_when_none() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path(); // Not a git repo

    let base = start_server().await;
    let client = reqwest::Client::new();

    client
        .post(format!("{base}/session-add"))
        .json(&SessionAddRequest {
            session_id: "sess-status-no-ctx".into(),
            transcript_path: None,
            cwd: Some(dir.to_str().unwrap().into()),
            permission_mode: None,
            tmux_pane: None,
            terminal_app: None,
        })
        .send()
        .await
        .unwrap();

    // Use raw JSON to check field presence
    let body: serde_json::Value = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let claudes = body["claudes"].as_array().unwrap();
    assert_eq!(claudes.len(), 1);
    let session_json = &claudes[0];
    let obj = session_json.as_object().unwrap();

    assert!(
        !obj.contains_key("branch") || obj["branch"].is_null(),
        "branch should be omitted or null in /status when None"
    );
    assert!(
        !obj.contains_key("tmux_session_name") || obj["tmux_session_name"].is_null(),
        "tmux_session_name should be omitted or null in /status when None"
    );
    assert!(
        !obj.contains_key("tmux_window_name") || obj["tmux_window_name"].is_null(),
        "tmux_window_name should be omitted or null in /status when None"
    );
}
