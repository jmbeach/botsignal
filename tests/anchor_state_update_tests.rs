// Tests for SESS-001: last_state_change_message_uuid updated by /state-update
//
// These tests FAIL until the implementation adds:
//   - Session.last_state_change_message_uuid field
//   - /state-update handler updates that field on state change

use botsignal::models::{AppState, Session, SessionAddRequest, State, StateUpdateRequest};
use std::io::Write;
use std::sync::{Arc, Mutex};
use tempfile::NamedTempFile;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Write JSONL lines to a NamedTempFile and return it (kept alive by caller).
fn write_transcript(lines: &[serde_json::Value]) -> NamedTempFile {
    let mut f = NamedTempFile::new().expect("tempfile");
    for line in lines {
        writeln!(f, "{}", serde_json::to_string(line).unwrap()).unwrap();
    }
    f.flush().unwrap();
    f
}

// ---------------------------------------------------------------------------
// Test: POST /state-update causes a state change → anchor is set to last uuid
// ---------------------------------------------------------------------------

#[tokio::test]
async fn state_update_state_change_sets_last_state_change_message_uuid() {
    // @spec SESS-001
    //
    // Scenario: State-update handler updates anchor on state change
    // WHEN a POST /state-update causes current_state to change
    // THEN session.last_state_change_message_uuid is set to the uuid of the
    //      last uuid-bearing entry in the session's transcript JSONL.

    let anchor_uuid = "eeeeeeee-9999-8888-7777-ffffffffffff";

    // Transcript with two uuid-bearing lines and a uuid-less line at the end.
    // Decision 6: anchor must be the last entry that has a uuid.
    let transcript_lines = vec![
        serde_json::json!({
            "type": "user",
            "uuid": "11111111-aaaa-bbbb-cccc-000000000001",
            "message": { "role": "user", "content": "Start a task" }
        }),
        serde_json::json!({
            "type": "assistant",
            "uuid": anchor_uuid,
            "message": {
                "role": "assistant",
                "content": [{"type": "text", "text": "Working on it…"}],
                "stop_reason": "end_turn"
            }
        }),
        // uuid-less — must not be chosen as anchor (Decision 6)
        serde_json::json!({
            "type": "permission-mode",
            "mode": "default"
        }),
    ];
    let transcript = write_transcript(&transcript_lines);
    let transcript_path = transcript.path().to_string_lossy().to_string();

    // Session starts with current_state = None (no state yet) so the first
    // /state-update will be a genuine state transition.
    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
    state_inner.sessions.insert(
        "anchor-su-sess".into(),
        Session {
            session_id: "anchor-su-sess".into(),
            transcript_path: Some(transcript_path),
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
            // @spec SESS-001
            last_state_change_message_uuid: None,
        },
    );
    let state: AppState = Arc::new(Mutex::new(state_inner));
    let app = botsignal::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let base = format!("http://{addr}");
    let client = reqwest::Client::new();

    let resp = client
        .post(format!("{base}/state-update"))
        .json(&StateUpdateRequest {
            session_id: "anchor-su-sess".into(),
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

    // Verify anchor via GET /status
    let raw: serde_json::Value = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    let uuid_in_status = raw["claudes"][0]["last_state_change_message_uuid"].as_str();
    assert_eq!(
        uuid_in_status,
        Some(anchor_uuid),
        "last_state_change_message_uuid should equal the last uuid-bearing transcript entry after a state change via /state-update, got: {:?}",
        uuid_in_status
    );

    drop(transcript);
}

// ---------------------------------------------------------------------------
// Test: POST /state-update with empty transcript → anchor is null
// ---------------------------------------------------------------------------

#[tokio::test]
async fn state_update_state_change_with_empty_transcript_sets_null_anchor() {
    // @spec SESS-001
    //
    // WHEN a state change occurs via /state-update but the transcript is empty,
    // THEN last_state_change_message_uuid SHALL be null.

    let transcript = write_transcript(&[]); // empty
    let transcript_path = transcript.path().to_string_lossy().to_string();

    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
    state_inner.sessions.insert(
        "anchor-su-empty".into(),
        Session {
            session_id: "anchor-su-empty".into(),
            transcript_path: Some(transcript_path),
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
            // @spec SESS-001
            last_state_change_message_uuid: None,
        },
    );
    let state: AppState = Arc::new(Mutex::new(state_inner));
    let app = botsignal::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let base = format!("http://{addr}");
    let client = reqwest::Client::new();

    let resp = client
        .post(format!("{base}/state-update"))
        .json(&StateUpdateRequest {
            session_id: "anchor-su-empty".into(),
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

    // Field must be present and null (SESS-001: included in all session JSON).
    assert!(
        raw["claudes"][0].get("last_state_change_message_uuid").is_some(),
        "last_state_change_message_uuid must be present in session JSON"
    );
    assert!(
        raw["claudes"][0]["last_state_change_message_uuid"].is_null(),
        "last_state_change_message_uuid should be null when transcript is empty, got: {:?}",
        raw["claudes"][0]["last_state_change_message_uuid"]
    );

    drop(transcript);
}

// ---------------------------------------------------------------------------
// Test: POST /state-update with no transcript_path → anchor stays null
// ---------------------------------------------------------------------------

#[tokio::test]
async fn state_update_state_change_with_no_transcript_path_sets_null_anchor() {
    // @spec SESS-001
    //
    // WHEN a state change occurs via /state-update and the session has no
    // transcript_path, THEN last_state_change_message_uuid SHALL be null.

    // Register a session via /session-add (no transcript_path) then do
    // a state-update to trigger a state change.
    let state: AppState = Arc::new(Mutex::new(State::with_platform(
        botsignal::platform::NoopPlatform,
    )));
    let app = botsignal::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    let base = format!("http://{addr}");
    let client = reqwest::Client::new();

    // Add a session with no transcript_path.
    client
        .post(format!("{base}/session-add"))
        .json(&SessionAddRequest {
            session_id: "anchor-su-nopath".into(),
            transcript_path: None,
            cwd: None,
            permission_mode: None,
            tmux_pane: None,
            terminal_app: None,
        })
        .send()
        .await
        .unwrap();

    // Trigger a state change.
    let resp = client
        .post(format!("{base}/state-update"))
        .json(&StateUpdateRequest {
            session_id: "anchor-su-nopath".into(),
            state: "idle".into(),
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

    let sess = raw["claudes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["session_id"].as_str() == Some("anchor-su-nopath"))
        .expect("session must be present in /status");

    assert!(
        sess.get("last_state_change_message_uuid").is_some(),
        "last_state_change_message_uuid must be present in session JSON"
    );
    assert!(
        sess["last_state_change_message_uuid"].is_null(),
        "last_state_change_message_uuid should be null when no transcript_path, got: {:?}",
        sess["last_state_change_message_uuid"]
    );
}
