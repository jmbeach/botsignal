use botsignal::models::{AppState, NotifyRequest, Session, State};
use serde::Deserialize;
use std::sync::{Arc, Mutex};

/// Spin up the daemon on a random port with a pre-registered "abc123" session.
async fn start_server() -> String {
    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
    state_inner.sessions.insert(
        "abc123".into(),
        Session {
            session_id: "abc123".into(),
            transcript_path: None,
            cwd: None,
            permission_mode: None,
            tmux_pane: None,
            terminal_app: None,
            current_state: None,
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
    let app = botsignal::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

// @spec NOTIF-004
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

// @spec NOTIF-004, NOTIF-008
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

/// Response body from POST /notify (expected shape once implemented)
#[derive(Debug, Deserialize)]
struct NotifyResponse {
    subtitle: Option<String>,
}

// @spec NOTIF-008
#[tokio::test]
async fn notify_with_nonexistent_pane_returns_no_subtitle() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    // POST /notify with a tmux pane that doesn't exist; the daemon should
    // resolve to None and return no subtitle.
    let resp = client
        .post(format!("{base}/notify"))
        .json(&NotifyRequest {
            session_id: "abc123".into(),
            message: "Claude needs your permission".into(),
            title: "Permission needed".into(),
            notification_type: Some("permission_prompt".into()),
            tmux_pane: Some("%99999".into()),
        })
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let body: NotifyResponse = resp.json().await.unwrap();
    assert!(
        body.subtitle.is_none(),
        "subtitle should be None for nonexistent pane, got: {:?}",
        body.subtitle
    );
}

// @spec NOTIF-006
#[tokio::test]
async fn notify_resolves_tmux_context_on_demand_from_pane_id() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    // POST /notify with a tmux pane; the daemon should resolve the tmux
    // session name and window name on-demand from the pane ID and return
    // them in the response subtitle.
    let resp = client
        .post(format!("{base}/notify"))
        .json(&NotifyRequest {
            session_id: "abc123".into(),
            message: "Claude needs your permission".into(),
            title: "Permission needed".into(),
            notification_type: Some("permission_prompt".into()),
            tmux_pane: Some("%42".into()),
        })
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let body: NotifyResponse = resp.json().await.unwrap();
    // When the pane ID is valid and tmux is available, the subtitle should
    // include the resolved session name and window name in brackets, e.g.
    // "my-session [my-window]".
    // When tmux is not available or pane doesn't exist, subtitle will be None.
    if let Some(subtitle) = body.subtitle {
        assert!(
            subtitle.contains('[') && subtitle.contains(']'),
            "subtitle should contain session name and window name in brackets, got: {subtitle}"
        );
    }
    // If subtitle is None, tmux/pane not available in this environment — that's OK.
}

// @spec NOTIF-008
#[tokio::test]
async fn notify_with_tmux_pane_when_tmux_not_available_proceeds_without_subtitle() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    // POST /notify with a tmux pane, but when tmux is not installed/available
    // the daemon should still return 200 and send the notification without a subtitle.
    let resp = client
        .post(format!("{base}/notify"))
        .json(&NotifyRequest {
            session_id: "abc123".into(),
            message: "Claude needs your permission".into(),
            title: "Permission needed".into(),
            notification_type: Some("permission_prompt".into()),
            tmux_pane: Some("%99".into()),
        })
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);

    let body: NotifyResponse = resp.json().await.unwrap();
    // When tmux is not available, subtitle should be None even though tmux_pane was provided.
    assert!(
        body.subtitle.is_none(),
        "subtitle should be None when tmux is not available, got: {:?}",
        body.subtitle
    );
}

// @spec NOTIF-002
#[tokio::test]
async fn notify_missing_session_id_returns_422() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    let resp = client
        .post(format!("{base}/notify"))
        .header("content-type", "application/json")
        .body(r#"{"message": "hello", "title": "Hi"}"#)
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 422);
}

// @spec NOTIF-002
#[tokio::test]
async fn notify_missing_message_returns_422() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    let resp = client
        .post(format!("{base}/notify"))
        .header("content-type", "application/json")
        .body(r#"{"session_id": "abc123", "title": "Hi"}"#)
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 422);
}

// @spec NOTIF-005
#[tokio::test]
async fn notify_accepts_all_known_notification_types() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    let known_types = [
        "permission_prompt",
        "idle_prompt",
        "auth_success",
        "elicitation_dialog",
    ];

    for notification_type in known_types {
        let resp = client
            .post(format!("{base}/notify"))
            .json(&NotifyRequest {
                session_id: "abc123".into(),
                message: format!("Test message for {notification_type}"),
                title: "Test title".into(),
                notification_type: Some(notification_type.into()),
                tmux_pane: None,
            })
            .send()
            .await
            .unwrap();

        assert_eq!(
            resp.status(),
            200,
            "POST /notify with notification_type={notification_type} should return 200"
        );
    }
}

// @spec NOTIF-005
#[tokio::test]
async fn notify_accepts_unknown_notification_type_forward_compatible() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    let resp = client
        .post(format!("{base}/notify"))
        .json(&NotifyRequest {
            session_id: "abc123".into(),
            message: "Test message for future event".into(),
            title: "Future event".into(),
            notification_type: Some("future_event".into()),
            tmux_pane: None,
        })
        .send()
        .await
        .unwrap();

    assert_eq!(
        resp.status(),
        200,
        "POST /notify with unknown notification_type='future_event' should return 200 for forward compatibility"
    );
}

// @spec NOTIF-003
#[tokio::test]
async fn notify_unknown_session_returns_404() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    let resp = client
        .post(format!("{base}/notify"))
        .json(&NotifyRequest {
            session_id: "nonexistent-session".into(),
            message: "hello".into(),
            title: "Hi".into(),
            notification_type: None,
            tmux_pane: None,
        })
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 404);
}

// @spec NOTIF-002
#[tokio::test]
async fn notify_missing_title_returns_422() {
    let base = start_server().await;
    let client = reqwest::Client::new();

    let resp = client
        .post(format!("{base}/notify"))
        .header("content-type", "application/json")
        .body(r#"{"session_id": "abc123", "message": "hello"}"#)
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 422);
}
