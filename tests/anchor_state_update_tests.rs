use botsignal::models::{AppState, Session, State, StateUpdateRequest};
use std::io::Write;
use std::sync::{Arc, Mutex};

/// Helper: build a pre-populated AppState from a single Session.
fn state_with_session(session: Session) -> AppState {
    let mut inner = State::with_platform(botsignal::platform::NoopPlatform);
    inner.sessions.insert(session.session_id.clone(), session);
    Arc::new(Mutex::new(inner))
}

/// Spin up the daemon with the given AppState and return the base URL.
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
// Test 1: /state-update shifts both anchors on a real state change [SESS-001]
// ---------------------------------------------------------------------------

#[tokio::test]
async fn state_update_shifts_both_anchors_on_real_state_change() {
    // @spec SESS-001, SESS-008

    // Write a transcript with two uuid-bearing entries; "uuid-B" is the latest.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("transcript.jsonl");
    let mut f = std::fs::File::create(&path).unwrap();
    writeln!(
        f,
        r#"{{"type":"assistant","uuid":"uuid-A","message":{{"stop_reason":"end_turn","content":[]}}}}"#
    )
    .unwrap();
    writeln!(
        f,
        r#"{{"type":"user","uuid":"uuid-B","message":{{"content":"hello again"}}}}"#
    )
    .unwrap();
    f.flush().unwrap();

    // Session starts with last = Some("uuid-A"), prev = None, state = "idle".
    let session = Session {
        session_id: "anchor-su-sess".into(),
        transcript_path: Some(path.to_str().unwrap().to_string()),
        cwd: Some("/tmp/test".to_string()),
        permission_mode: None,
        tmux_pane: None,
        terminal_app: None,
        current_state: Some("idle".into()),
        last_lines: None,
        last_updated: None,
        branch: None,
        tmux_session_name: None,
        tmux_window_name: None,
        pinned: false,
        last_state_change_message_uuid: Some("uuid-A".into()),
        prev_state_change_message_uuid: None,
    };

    let state = state_with_session(session);
    let base = start_server(state.clone()).await;
    let client = reqwest::Client::new();

    // POST /state-update with a different state (idle → active triggers a real transition).
    let resp = client
        .post(format!("{base}/state-update"))
        .json(&StateUpdateRequest {
            session_id: "anchor-su-sess".into(),
            state: "active".into(),
        })
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200, "POST /state-update should return 200");

    // Verify anchors were shifted: prev gets the old last ("uuid-A"), last gets "uuid-B".
    let guard = state.lock().unwrap();
    let s = guard.sessions.get("anchor-su-sess").unwrap();
    assert_eq!(
        s.prev_state_change_message_uuid.as_deref(),
        Some("uuid-A"),
        "prev should be set to the value last held before the transition"
    );
    assert_eq!(
        s.last_state_change_message_uuid.as_deref(),
        Some("uuid-B"),
        "last should be set to the latest uuid-bearing transcript entry"
    );
}

// ---------------------------------------------------------------------------
// Test 2: /state-update idempotent same-state advances neither anchor [SESS-001]
// ---------------------------------------------------------------------------

#[tokio::test]
async fn state_update_same_state_does_not_advance_anchors() {
    // @spec SESS-001, SESS-010

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("transcript.jsonl");
    let mut f = std::fs::File::create(&path).unwrap();
    writeln!(
        f,
        r#"{{"type":"assistant","uuid":"uuid-L","message":{{"stop_reason":"end_turn","content":[]}}}}"#
    )
    .unwrap();
    f.flush().unwrap();

    // Session starts with prev = Some("uuid-P"), last = Some("uuid-L"), state = "idle".
    let session = Session {
        session_id: "anchor-idem-sess".into(),
        transcript_path: Some(path.to_str().unwrap().to_string()),
        cwd: Some("/tmp/test".to_string()),
        permission_mode: None,
        tmux_pane: None,
        terminal_app: None,
        current_state: Some("idle".into()),
        last_lines: None,
        last_updated: None,
        branch: None,
        tmux_session_name: None,
        tmux_window_name: None,
        pinned: false,
        last_state_change_message_uuid: Some("uuid-L".into()),
        prev_state_change_message_uuid: Some("uuid-P".into()),
    };

    let state = state_with_session(session);
    let base = start_server(state.clone()).await;
    let client = reqwest::Client::new();

    // POST /state-update with the same state ("idle") — should be a no-op for anchors.
    let resp = client
        .post(format!("{base}/state-update"))
        .json(&StateUpdateRequest {
            session_id: "anchor-idem-sess".into(),
            state: "idle".into(),
        })
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200, "Idempotent /state-update should return 200");

    // Anchors must be unchanged.
    let guard = state.lock().unwrap();
    let s = guard.sessions.get("anchor-idem-sess").unwrap();
    assert_eq!(
        s.prev_state_change_message_uuid.as_deref(),
        Some("uuid-P"),
        "prev anchor must not change on idempotent same-state call"
    );
    assert_eq!(
        s.last_state_change_message_uuid.as_deref(),
        Some("uuid-L"),
        "last anchor must not change on idempotent same-state call"
    );
}
