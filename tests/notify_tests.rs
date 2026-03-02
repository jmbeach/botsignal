use claudewatch::models::{AppState, NotifyRequest, State};
use std::sync::{Arc, Mutex};

/// Spin up the daemon on a random port and return the base URL.
async fn start_server() -> String {
    let state: AppState = Arc::new(Mutex::new(State::default()));
    let app = claudewatch::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn notify_with_tmux_pane_returns_200() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    let resp = client
        .post(format!("{base}/notify"))
        .json(&NotifyRequest {
            session_id: "abc123".into(),
            message: "Claude needs your permission to use Bash".into(),
            title: "Permission needed".into(),
            notification_type: Some("permission_prompt".into()),
            tmux_pane: Some("%42".into()),
        })
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);
}

#[tokio::test]
async fn notify_without_tmux_pane_returns_200() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    let resp = client
        .post(format!("{base}/notify"))
        .json(&NotifyRequest {
            session_id: "abc123".into(),
            message: "Task completed successfully".into(),
            title: "Task complete".into(),
            notification_type: Some("task_complete".into()),
            tmux_pane: None,
        })
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);
}
