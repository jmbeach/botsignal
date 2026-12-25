mod common;

use botsignal::models::{AppState, NotifyRequest, State, StateUpdateRequest, StatusResponse};
use std::sync::{Arc, Mutex};

/// Spin up the daemon on a random port and return the base URL.
async fn start_server() -> String {
    let state: AppState = Arc::new(Mutex::new(State::with_platform(
        botsignal::platform::NoopPlatform,
    )));
    let app = botsignal::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

/// Spin up the daemon with a pre-registered session.
async fn start_server_with_session(session_id: &str) -> String {
    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
    state_inner
        .sessions
        .insert(session_id.into(), common::session(session_id));
    let state: AppState = Arc::new(Mutex::new(state_inner));
    let app = botsignal::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

// ---------------------------------------------------------------------------
// Test that state-update endpoint updates state and returns 200
// ---------------------------------------------------------------------------

// @spec SESS-008
#[tokio::test]
async fn state_update_sets_session_state_and_returns_200() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    // Register a session first
    client
        .post(format!("{base}/session-add"))
        .json(&common::session_add_request("state-sess"))
        .send()
        .await
        .unwrap();

    // Send state-update to set state to "idle"
    let resp = client
        .post(format!("{base}/state-update"))
        .json(&StateUpdateRequest {
            session_id: "state-sess".into(),
            state: "idle".into(),
        })
        .send()
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        200,
        "POST /state-update for existing session should return 200"
    );

    // Verify state is reflected in /status
    let status: StatusResponse = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    assert_eq!(status.claudes.len(), 1);

    let raw: serde_json::Value = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let current_state = raw["claudes"][0]["current_state"].as_str();
    assert_eq!(
        current_state,
        Some("idle"),
        "Session current_state should be 'idle' after state-update, got: {:?}",
        current_state
    );
}

// ---------------------------------------------------------------------------
// Test that state-update for unknown session returns 404
// ---------------------------------------------------------------------------

// @spec SESS-008
#[tokio::test]
async fn state_update_for_unknown_session_returns_404() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    // Send state-update for a session that doesn't exist
    let resp = client
        .post(format!("{base}/state-update"))
        .json(&StateUpdateRequest {
            session_id: "nonexistent-session".into(),
            state: "active".into(),
        })
        .send()
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        404,
        "POST /state-update for nonexistent session should return 404"
    );
}

// ---------------------------------------------------------------------------
// Test that non-stop notification sets state to waiting_for_user
// ---------------------------------------------------------------------------

// @spec SESS-007
#[tokio::test]
async fn notify_non_stop_sets_state_to_waiting_for_user() {
    let base = start_server_with_session("notify-state-sess").await;
    let client = reqwest::Client::new();

    // A type that maps to neither idle nor waiting_for_permission
    let resp = client
        .post(format!("{base}/notify"))
        .json(&NotifyRequest {
            session_id: "notify-state-sess".into(),
            message: "Claude is idle".into(),
            title: "Idle".into(),
            notification_type: Some("elicitation_dialog".into()),
            tmux_pane: None,
        })
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    // Verify session state is now "waiting_for_user" via /status.
    // This will fail because the notify handler doesn't update session state yet
    // and Session doesn't have current_state field.
    let raw: serde_json::Value = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let current_state = raw["claudes"][0]["current_state"].as_str();
    assert_eq!(
        current_state,
        Some("waiting_for_user"),
        "Session current_state should be 'waiting_for_user' after non-stop notification, got: {:?}",
        current_state
    );
}

// ---------------------------------------------------------------------------
// Test that state-active (POST /state-update with state=active) works from idle
// ---------------------------------------------------------------------------

// @spec SESS-008
#[tokio::test]
async fn state_update_active_from_idle_returns_200() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    // Register a session (starts as active)
    client
        .post(format!("{base}/session-add"))
        .json(&common::session_add_request("active-test"))
        .send()
        .await
        .unwrap();

    // Set to idle first
    client
        .post(format!("{base}/state-update"))
        .json(&StateUpdateRequest {
            session_id: "active-test".into(),
            state: "idle".into(),
        })
        .send()
        .await
        .unwrap();

    // Now set back to active (simulates UserPromptSubmit hook calling state-active)
    let resp = client
        .post(format!("{base}/state-update"))
        .json(&StateUpdateRequest {
            session_id: "active-test".into(),
            state: "active".into(),
        })
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let raw: serde_json::Value = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    assert_eq!(
        raw["claudes"][0]["current_state"].as_str(),
        Some("active"),
        "Session should be 'active' after state-update from idle"
    );
}

// ---------------------------------------------------------------------------
// Test that setting active on already-active session is idempotent
// ---------------------------------------------------------------------------

// @spec SESS-008,SESS-010
#[tokio::test]
async fn state_update_active_is_idempotent() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    // Register a session (starts as active)
    client
        .post(format!("{base}/session-add"))
        .json(&common::session_add_request("idem-test"))
        .send()
        .await
        .unwrap();

    // Set active again (already active from session-add)
    let resp = client
        .post(format!("{base}/state-update"))
        .json(&StateUpdateRequest {
            session_id: "idem-test".into(),
            state: "active".into(),
        })
        .send()
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        200,
        "Setting active on already-active session should return 200"
    );

    let raw: serde_json::Value = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    assert_eq!(
        raw["claudes"][0]["current_state"].as_str(),
        Some("active"),
        "Session should remain 'active' after idempotent state-update"
    );
}

// ---------------------------------------------------------------------------
// Notification types sent while the session sits at its prompt map to idle
// ---------------------------------------------------------------------------

// @spec SESS-005
#[tokio::test]
async fn idle_prompt_and_auth_success_set_state_to_idle() {
    for ntype in ["idle_prompt", "auth_success"] {
        let id = format!("prompt-{ntype}");
        let base = start_server_with_session(&id).await;
        let client = reqwest::Client::new();
        let resp = client
            .post(format!("{base}/notify"))
            .json(&NotifyRequest {
                session_id: id.clone(),
                message: "m".into(),
                title: "t".into(),
                notification_type: Some(ntype.into()),
                tmux_pane: None,
            })
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), 200);
        let raw: serde_json::Value = client
            .get(format!("{base}/status"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(
            raw["claudes"][0]["current_state"].as_str(),
            Some("idle"),
            "{ntype} should set the session idle"
        );
    }
}
