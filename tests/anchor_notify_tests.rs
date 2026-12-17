use botsignal::models::{AppState, NotifyRequest, Session, State};
use serde::Deserialize;
use std::io::Write;
use std::sync::{Arc, Mutex};
use tempfile::NamedTempFile;

// ---------------------------------------------------------------------------
// Local mirror of Session used to deserialize GET /status responses.
// Includes the two new anchor fields that do not yet exist on the real struct
// (they will fail to compile until SESS-001 is implemented).
// ---------------------------------------------------------------------------
#[derive(Debug, Deserialize)]
struct SessionView {
    session_id: String,
    current_state: Option<String>,
    prev_state_change_message_uuid: Option<String>,
    last_state_change_message_uuid: Option<String>,
}

#[derive(Debug, Deserialize)]
struct StatusResponse {
    claudes: Vec<SessionView>,
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Write a minimal transcript JSONL file where the last uuid-bearing line
/// carries the supplied uuid string, then return the file (kept alive by
/// returning it so the caller can drop it when done).
fn make_transcript(last_uuid: &str) -> NamedTempFile {
    let mut f = NamedTempFile::new().expect("tempfile");
    // A uuid-less line first
    writeln!(f, r#"{{"type":"system","content":"session started"}}"#).unwrap();
    // A uuid-bearing line with the desired uuid
    writeln!(
        f,
        r#"{{"type":"assistant","uuid":"{last_uuid}","content":"hello"}}"#
    )
    .unwrap();
    f
}

/// Spin up a server with a single pre-registered session.  Returns the base
/// URL and the `AppState` handle so tests can inspect in-memory state after
/// HTTP round-trips.
async fn start_server_with_session(session: Session) -> (String, AppState) {
    let mut state_inner = State::with_platform(botsignal::platform::NoopPlatform);
    state_inner
        .sessions
        .insert(session.session_id.clone(), session);
    let state: AppState = Arc::new(Mutex::new(state_inner));
    let app = botsignal::build_router(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{addr}"), state)
}

/// Fetch the single session view from GET /status.
async fn fetch_session(base: &str, session_id: &str) -> SessionView {
    let body: StatusResponse = reqwest::Client::new()
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    body.claudes
        .into_iter()
        .find(|s| s.session_id == session_id)
        .expect("session not found in /status response")
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

/// POST /notify that causes a real current_state change shifts prev <- last,
/// last <- uuid of the latest transcript entry at transition time.
///
/// @spec SESS-001, SESS-006
#[tokio::test]
async fn notify_shifts_prev_and_last_on_real_state_change() {
    // @spec SESS-001
    let transcript = make_transcript("uuid-B");
    let transcript_path = transcript.path().to_str().unwrap().to_string();

    // Session starts with last = "uuid-A", prev = None, state = None so any
    // /notify will constitute a real state change (None -> something).
    let session = Session {
        session_id: "sess-shift".into(),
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
        // These fields do not yet exist — this is intentional: the test is
        // expected to fail to compile until SESS-001 is implemented.
        last_state_change_message_uuid: Some("uuid-A".to_string()),
        prev_state_change_message_uuid: None,
    };

    let (base, _state) = start_server_with_session(session).await;
    let client = reqwest::Client::new();

    // POST /notify with permission_prompt — maps to "waiting_for_permission",
    // which differs from None, so this is a real state transition.
    let resp = client
        .post(format!("{base}/notify"))
        .json(&NotifyRequest {
            session_id: "sess-shift".into(),
            message: "Claude needs permission".into(),
            title: "Permission needed".into(),
            notification_type: Some("permission_prompt".into()),
            tmux_pane: None,
        })
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);

    let view = fetch_session(&base, "sess-shift").await;

    assert_eq!(
        view.prev_state_change_message_uuid.as_deref(),
        Some("uuid-A"),
        "prev should be promoted from the old last value"
    );
    assert_eq!(
        view.last_state_change_message_uuid.as_deref(),
        Some("uuid-B"),
        "last should be updated to the latest transcript uuid at transition time"
    );

    drop(transcript); // keep tempfile alive until here
}

/// POST /notify that resolves to the SAME current_state must NOT advance
/// either anchor.
///
/// @spec SESS-001, SESS-010, SESS-007
#[tokio::test]
async fn notify_idempotent_same_state_does_not_advance_anchors() {
    // @spec SESS-001
    let transcript = make_transcript("uuid-new");
    let transcript_path = transcript.path().to_str().unwrap().to_string();

    // Session is already in "waiting_for_user" state — a /notify with the
    // default notification_type also resolves to "waiting_for_user", so no
    // real state transition occurs.
    let session = Session {
        session_id: "sess-idempotent".into(),
        transcript_path: Some(transcript_path),
        cwd: None,
        permission_mode: None,
        tmux_pane: None,
        terminal_app: None,
        current_state: Some("waiting_for_user".to_string()),
        last_lines: None,
        last_updated: None,
        branch: None,
        tmux_session_name: None,
        tmux_window_name: None,
        pinned: false,
        // These fields do not yet exist — intentionally failing to compile.
        last_state_change_message_uuid: Some("uuid-L".to_string()),
        prev_state_change_message_uuid: Some("uuid-P".to_string()),
    };

    let (base, _state) = start_server_with_session(session).await;
    let client = reqwest::Client::new();

    // notification_type = None resolves to "waiting_for_user" (the _ arm),
    // which matches the session's current_state — idempotent call.
    let resp = client
        .post(format!("{base}/notify"))
        .json(&NotifyRequest {
            session_id: "sess-idempotent".into(),
            message: "Still waiting".into(),
            title: "Update".into(),
            notification_type: None,
            tmux_pane: None,
        })
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);

    let view = fetch_session(&base, "sess-idempotent").await;

    assert_eq!(
        view.prev_state_change_message_uuid.as_deref(),
        Some("uuid-P"),
        "prev anchor must not change on idempotent same-state call"
    );
    assert_eq!(
        view.last_state_change_message_uuid.as_deref(),
        Some("uuid-L"),
        "last anchor must not change on idempotent same-state call"
    );

    drop(transcript);
}

/// First real state transition where prev was None and last held an initial
/// uuid: after the transition prev becomes the old last and last becomes the
/// current transcript tail.
///
/// @spec SESS-001, SESS-005
#[tokio::test]
async fn notify_first_real_transition_promotes_last_to_prev() {
    // @spec SESS-001
    let transcript = make_transcript("uuid-current");
    let transcript_path = transcript.path().to_str().unwrap().to_string();

    // Freshly-discovered session: prev = None, last = "uuid-init",
    // current_state = None so any /notify triggers the first real transition.
    let session = Session {
        session_id: "sess-first".into(),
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
        // These fields do not yet exist — intentionally failing to compile.
        last_state_change_message_uuid: Some("uuid-init".to_string()),
        prev_state_change_message_uuid: None,
    };

    let (base, _state) = start_server_with_session(session).await;
    let client = reqwest::Client::new();

    // "stop" maps to "idle" — differs from None, so it's a real transition.
    let resp = client
        .post(format!("{base}/notify"))
        .json(&NotifyRequest {
            session_id: "sess-first".into(),
            message: "Task complete".into(),
            title: "Done".into(),
            notification_type: Some("stop".into()),
            tmux_pane: None,
        })
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);

    let view = fetch_session(&base, "sess-first").await;

    assert_eq!(
        view.prev_state_change_message_uuid.as_deref(),
        Some("uuid-init"),
        "prev should be promoted from the old last value on first transition"
    );
    assert_eq!(
        view.last_state_change_message_uuid.as_deref(),
        Some("uuid-current"),
        "last should be the latest transcript uuid at first transition time"
    );

    drop(transcript);
}
