use botsignal::models::{
    AppState, SessionAddRequest, SessionRemoveRequest, State, StatusResponse,
};
use std::sync::{Arc, Mutex};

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

// @spec REG-005
#[tokio::test]
async fn successful_session_add() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    let resp = client
        .post(format!("{base}/session-add"))
        .json(&SessionAddRequest {
            session_id: "sess-1".into(),
            transcript_path: None,
            cwd: None,
            permission_mode: None,
            tmux_pane: None,
            terminal_app: None,
        })
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);
}

// @spec REG-006
#[tokio::test]
async fn duplicate_session_add_updates_and_returns_200() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    let resp1 = client
        .post(format!("{base}/session-add"))
        .json(&SessionAddRequest {
            session_id: "sess-dup".into(),
            transcript_path: None,
            cwd: Some("/first".into()),
            permission_mode: None,
            tmux_pane: Some("pane-old".into()),
            terminal_app: None,
        })
        .send()
        .await
        .unwrap();
    assert_eq!(resp1.status(), 200);

    let resp2 = client
        .post(format!("{base}/session-add"))
        .json(&SessionAddRequest {
            session_id: "sess-dup".into(),
            transcript_path: None,
            cwd: Some("/updated".into()),
            permission_mode: None,
            tmux_pane: Some("pane-new".into()),
            terminal_app: None,
        })
        .send()
        .await
        .unwrap();
    assert_eq!(resp2.status(), 200);

    // Verify the session was updated, not duplicated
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
    assert_eq!(session.session_id, "sess-dup");
    assert_eq!(session.cwd.as_deref(), Some("/updated"));
    assert_eq!(session.tmux_pane.as_deref(), Some("pane-new"));
}

// @spec REG-013
#[tokio::test]
async fn successful_session_remove() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    // Add a session first
    client
        .post(format!("{base}/session-add"))
        .json(&SessionAddRequest {
            session_id: "sess-rm".into(),
            transcript_path: None,
            cwd: None,
            permission_mode: None,
            tmux_pane: None,
            terminal_app: None,
        })
        .send()
        .await
        .unwrap();

    // Remove it
    let resp = client
        .post(format!("{base}/session-remove"))
        .json(&SessionRemoveRequest {
            session_id: "sess-rm".into(),
        })
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);

    // Verify it is gone
    let status: StatusResponse = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    assert!(
        status.claudes.is_empty(),
        "session should be removed from status"
    );
}

// @spec REG-014
#[tokio::test]
async fn remove_non_existent_session_is_idempotent() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    let resp = client
        .post(format!("{base}/session-remove"))
        .json(&SessionRemoveRequest {
            session_id: "does-not-exist".into(),
        })
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);
}

// @spec REG-016
#[tokio::test]
async fn sessions_exist_in_status() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    for id in ["alpha", "beta", "gamma"] {
        client
            .post(format!("{base}/session-add"))
            .json(&SessionAddRequest {
                session_id: id.into(),
                transcript_path: None,
                cwd: None,
                permission_mode: None,
                tmux_pane: None,
                terminal_app: None,
            })
            .send()
            .await
            .unwrap();
    }

    let status: StatusResponse = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    assert_eq!(status.claudes.len(), 3);
    let mut ids: Vec<String> = status
        .claudes
        .iter()
        .map(|s| s.session_id.clone())
        .collect();
    ids.sort();
    assert_eq!(ids, vec!["alpha", "beta", "gamma"]);
}

// @spec REG-017
#[tokio::test]
async fn no_active_sessions_returns_empty_claudes() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    let resp = client.get(format!("{base}/status")).send().await.unwrap();

    assert_eq!(resp.status(), 200);

    let body: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(body, serde_json::json!({"claudes": []}));
}

// @spec REG-001,REG-002
#[tokio::test]
async fn full_session_payload_all_fields_present() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    client
        .post(format!("{base}/session-add"))
        .json(&SessionAddRequest {
            session_id: "full-session".into(),
            transcript_path: Some("/tmp/transcript.jsonl".into()),
            cwd: Some("/home/user/project".into()),
            permission_mode: Some("plan".into()),
            tmux_pane: Some("%3".into()),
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
    assert_eq!(session.session_id, "full-session");
    assert_eq!(
        session.transcript_path.as_deref(),
        Some("/tmp/transcript.jsonl")
    );
    assert_eq!(session.cwd.as_deref(), Some("/home/user/project"));
    assert_eq!(session.permission_mode.as_deref(), Some("plan"));
    assert_eq!(session.tmux_pane.as_deref(), Some("%3"));
}
