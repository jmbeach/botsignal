// Integration tests for POST /session-add enrichment with context fields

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

// @spec REG-008,DISC-019
#[tokio::test]
async fn session_add_with_git_repo_cwd_populates_branch() {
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
            session_id: "sess-git".into(),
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
    assert!(
        session.branch.is_some(),
        "branch should be populated for session with git repo cwd"
    );
    let branch = session.branch.as_deref().unwrap();
    assert!(
        branch == "main" || branch == "master",
        "branch should match repo's default branch, got: {branch}"
    );
}

// @spec REG-008,DISC-020
#[tokio::test]
async fn session_add_with_non_git_cwd_has_no_branch() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path();

    let base = start_server().await;
    let client = reqwest::Client::new();

    client
        .post(format!("{base}/session-add"))
        .json(&SessionAddRequest {
            session_id: "sess-no-git".into(),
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
    assert!(
        session.branch.is_none(),
        "branch should be None for session with non-git cwd"
    );
}
