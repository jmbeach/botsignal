use botsignal::models::{AppState, SessionAddRequest, State, StatusResponse};
use botsignal::reaper::run_sweep_shared;
use std::sync::{Arc, Mutex};

/// Spin up the daemon on a random port and return (base_url, shared_state).
async fn start_server() -> (String, AppState) {
    let state: AppState = Arc::new(Mutex::new(State::with_platform(botsignal::platform::NoopPlatform)));
    let app = botsignal::build_router(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{addr}"), state)
}

// @spec REAP-004,REAP-008,REAP-009
#[tokio::test]
async fn stale_session_reaped_after_grace_period() {
    let (base, state) = start_server().await;
    let client = reqwest::Client::new();

    // Add a session via HTTP
    let resp = client
        .post(format!("{base}/session-add"))
        .json(&SessionAddRequest {
            session_id: "sess-stale".into(),
            transcript_path: None,
            cwd: Some("/tmp/fake-project".into()),
            permission_mode: None,
            tmux_pane: None,
            terminal_app: None,
        })
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);

    // Verify session exists
    let status: StatusResponse = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(status.claudes.len(), 1);

    // First sweep with no matching processes — should mark as stale candidate but NOT remove
    let no_processes = vec![];
    run_sweep_shared(&state, &no_processes);

    let status: StatusResponse = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        status.claudes.len(),
        1,
        "session should survive first sweep (grace period)"
    );

    // Second sweep with no matching processes — session was stale candidate, now should be removed
    run_sweep_shared(&state, &no_processes);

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
        "session should be removed after two consecutive stale sweeps"
    );
}
