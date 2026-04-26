// Tests for SESS-001: last_state_change_message_uuid updated by /notify
//
// These tests FAIL until the implementation adds:
//   - Session.last_state_change_message_uuid field
//   - /notify handler updates that field on state change

use botsignal::models::{AppState, NotifyRequest, Session, State};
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

/// Spin up the axum daemon pre-seeded with one session pointing at `transcript_path`.
/// Returns the base URL.
async fn start_server_with_transcript(
    session_id: &str,
    transcript_path: Option<String>,
    initial_state: Option<String>,
) -> String {
    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
    state_inner.sessions.insert(
        session_id.into(),
        Session {
            session_id: session_id.into(),
            transcript_path,
            cwd: None,
            permission_mode: None,
            tmux_pane: None,
            terminal_app: None,
            current_state: initial_state,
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
    format!("http://{addr}")
}

// ---------------------------------------------------------------------------
// Test 1: POST /notify causes a state change → anchor is set to last uuid
// ---------------------------------------------------------------------------

#[tokio::test]
async fn notify_state_change_sets_last_state_change_message_uuid() {
    // @spec SESS-001
    //
    // Scenario: Notify handler updates anchor on state change
    // WHEN a POST /notify causes current_state to change
    // THEN session.last_state_change_message_uuid is set to the uuid of the
    //      last transcript entry that carries a uuid field.

    let anchor_uuid = "aaaaaaaa-1111-2222-3333-bbbbbbbbbbbb";

    // Build a transcript with two uuid-bearing entries and one uuid-less entry at the tail.
    // Decision 6: anchor should be the last entry that HAS a uuid, not the last line.
    let transcript_lines = vec![
        serde_json::json!({
            "type": "user",
            "uuid": "aaaaaaaa-0000-0000-0000-000000000001",
            "message": { "role": "user", "content": "Hello" }
        }),
        serde_json::json!({
            "type": "assistant",
            "uuid": anchor_uuid,
            "message": {
                "role": "assistant",
                "content": [{"type": "text", "text": "Hi there"}],
                "stop_reason": "end_turn"
            }
        }),
        // uuid-less entry — should NOT be chosen as anchor (Decision 6)
        serde_json::json!({
            "type": "file-history-snapshot",
            "files": []
        }),
    ];
    let transcript = write_transcript(&transcript_lines);
    let transcript_path = transcript.path().to_string_lossy().to_string();

    // Session starts with no state (None), so any notification that sets state
    // constitutes a state transition.
    let base =
        start_server_with_transcript("anchor-notify-sess", Some(transcript_path), None).await;
    let client = reqwest::Client::new();

    let resp = client
        .post(format!("{base}/notify"))
        .json(&NotifyRequest {
            session_id: "anchor-notify-sess".into(),
            message: "Claude is idle".into(),
            title: "Idle".into(),
            notification_type: Some("idle_prompt".into()),
            tmux_pane: None,
        })
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200, "POST /notify should return 200");

    // Check the session anchor via GET /status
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
        "last_state_change_message_uuid should be set to the last uuid-bearing transcript entry after a state change via /notify, got: {:?}",
        uuid_in_status
    );

    // Keep transcript alive until assertions are done.
    drop(transcript);
}

// ---------------------------------------------------------------------------
// Test 2: POST /notify with empty transcript → anchor is null
// ---------------------------------------------------------------------------

#[tokio::test]
async fn notify_state_change_with_empty_transcript_sets_null_anchor() {
    // @spec SESS-001
    //
    // WHEN a state change occurs via /notify but the transcript has no entries,
    // THEN last_state_change_message_uuid SHALL be null.

    let transcript = write_transcript(&[]); // empty transcript
    let transcript_path = transcript.path().to_string_lossy().to_string();

    let base =
        start_server_with_transcript("anchor-empty-sess", Some(transcript_path), None).await;
    let client = reqwest::Client::new();

    let resp = client
        .post(format!("{base}/notify"))
        .json(&NotifyRequest {
            session_id: "anchor-empty-sess".into(),
            message: "Claude is idle".into(),
            title: "Idle".into(),
            notification_type: Some("idle_prompt".into()),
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

    // The field must be present in the serialized session (SESS-001),
    // and its value must be JSON null (not absent).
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
// Test 3: Idempotent /notify (same state) does NOT advance anchor
// ---------------------------------------------------------------------------

#[tokio::test]
async fn notify_same_state_does_not_advance_anchor() {
    // @spec SESS-001
    //
    // Decision 8: Anchor advances only on real state transitions.
    // WHEN /notify is called with the SAME current_state the session already has,
    // THEN last_state_change_message_uuid remains unchanged even if the transcript
    //      has grown since the last state change.

    let first_uuid = "cccccccc-1111-2222-3333-aaaaaaaaaaaa";
    let second_uuid = "dddddddd-4444-5555-6666-bbbbbbbbbbbb";

    // Start with a transcript that has one message.
    let mut transcript = NamedTempFile::new().expect("tempfile");
    let first_line = serde_json::json!({
        "type": "assistant",
        "uuid": first_uuid,
        "message": {
            "role": "assistant",
            "content": [{"type": "text", "text": "Hello"}],
            "stop_reason": "end_turn"
        }
    });
    writeln!(transcript, "{}", serde_json::to_string(&first_line).unwrap()).unwrap();
    transcript.flush().unwrap();

    let transcript_path = transcript.path().to_string_lossy().to_string();

    // Session already has current_state = "waiting_for_user" and an existing
    // anchor pointing at first_uuid. This simulates a prior state change having
    // already recorded the anchor.
    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
    state_inner.sessions.insert(
        "idem-anchor-sess".into(),
        Session {
            session_id: "idem-anchor-sess".into(),
            transcript_path: Some(transcript_path.clone()),
            cwd: None,
            permission_mode: None,
            tmux_pane: None,
            terminal_app: None,
            current_state: Some("waiting_for_user".into()),
            last_lines: None,
            last_updated: None,
            branch: None,
            tmux_session_name: None,
            tmux_window_name: None,
            pinned: false,
            // @spec SESS-001 — pre-set anchor from the prior state change
            last_state_change_message_uuid: Some(first_uuid.to_string()),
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

    // Append a new message to the transcript to simulate growth since the last
    // state change.
    let second_line = serde_json::json!({
        "type": "user",
        "uuid": second_uuid,
        "message": { "role": "user", "content": "Please continue" }
    });
    writeln!(
        transcript,
        "{}",
        serde_json::to_string(&second_line).unwrap()
    )
    .unwrap();
    transcript.flush().unwrap();

    // Send /notify with the SAME state ("waiting_for_user") — idempotent call.
    let resp = client
        .post(format!("{base}/notify"))
        .json(&NotifyRequest {
            session_id: "idem-anchor-sess".into(),
            message: "Claude is waiting".into(),
            title: "Waiting".into(),
            notification_type: Some("idle_prompt".into()),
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

    let uuid_in_status = raw["claudes"][0]["last_state_change_message_uuid"].as_str();
    assert_eq!(
        uuid_in_status,
        Some(first_uuid),
        "Idempotent /notify with same state must NOT advance the anchor (should still be first_uuid), got: {:?}",
        uuid_in_status
    );

    drop(transcript);
}
