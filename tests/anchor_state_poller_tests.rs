use botsignal::models::{AppState, Session, State};
use botsignal::state_poller;
use std::io::Write;
use std::sync::{Arc, Mutex};

/// Helper: build an AppState pre-loaded with a single session.
fn state_with_session(session: Session) -> AppState {
    let mut inner = State::with_platform(botsignal::platform::NoopPlatform);
    inner.sessions.insert(session.session_id.clone(), session);
    Arc::new(Mutex::new(inner))
}

// ---------------------------------------------------------------------------
// Test 3: state poller shifts anchors when inferred state changes [SESS-001]
// ---------------------------------------------------------------------------

#[test]
fn state_poller_shifts_anchors_when_state_changes() {
    // @spec SESS-001, SESS-018

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("transcript.jsonl");

    // Write a transcript whose last uuid-bearing entry is "uuid-B" and whose
    // content infers to "idle" (end_turn).  The session's stored state is "active"
    // so the poller will detect a real transition.
    let mut f = std::fs::File::create(&path).unwrap();
    writeln!(
        f,
        r#"{{"type":"user","uuid":"uuid-A","message":{{"content":"hello"}}}}"#
    )
    .unwrap();
    writeln!(
        f,
        r#"{{"type":"assistant","uuid":"uuid-B","message":{{"stop_reason":"end_turn","content":[{{"type":"text","text":"Done."}}]}}}}"#
    )
    .unwrap();
    f.flush().unwrap();

    // Session: stored state = "active" (different from inferred "idle"),
    // last = Some("uuid-A"), prev = None.
    let mut session = Session {
        session_id: "poller-shift-sess".into(),
        transcript_path: Some(path.to_str().unwrap().to_string()),
        cwd: Some("/tmp/test".to_string()),
        permission_mode: None,
        tmux_pane: None,
        terminal_app: None,
        current_state: Some("active".into()),
        last_lines: None,
        last_updated: Some("2000-01-01T00:00:00+00:00".to_string()),
        branch: None,
        tmux_session_name: None,
        tmux_window_name: None,
        pinned: false,
        last_state_change_message_uuid: Some("uuid-A".into()),
        prev_state_change_message_uuid: None,
    };

    let state = state_with_session(session);

    // Run one poller cycle — this should detect active → idle and shift anchors.
    state_poller::poll_state_shared(&state);

    let guard = state.lock().unwrap();
    let s = guard.sessions.get("poller-shift-sess").unwrap();

    // Inferred state should now be "idle".
    assert_eq!(
        s.current_state.as_deref(),
        Some("idle"),
        "Poller should have updated state to idle"
    );

    // Anchors: prev gets the old last ("uuid-A"), last gets the newest entry ("uuid-B").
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
// Test 4: state poller idempotent inferred-same-state advances neither [SESS-001]
// ---------------------------------------------------------------------------

#[test]
fn state_poller_same_state_does_not_advance_anchors() {
    // @spec SESS-001

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("transcript.jsonl");

    // Write a transcript that infers to "idle" (end_turn).
    let mut f = std::fs::File::create(&path).unwrap();
    writeln!(
        f,
        r#"{{"type":"assistant","uuid":"uuid-L","message":{{"stop_reason":"end_turn","content":[]}}}}"#
    )
    .unwrap();
    f.flush().unwrap();

    // Session: stored state already matches inferred state ("idle").
    // Anchors: prev = Some("uuid-P"), last = Some("uuid-L").
    let session = Session {
        session_id: "poller-idem-sess".into(),
        transcript_path: Some(path.to_str().unwrap().to_string()),
        cwd: Some("/tmp/test".to_string()),
        permission_mode: None,
        tmux_pane: None,
        terminal_app: None,
        current_state: Some("idle".into()),
        last_lines: None,
        last_updated: Some("2000-01-01T00:00:00+00:00".to_string()),
        branch: None,
        tmux_session_name: None,
        tmux_window_name: None,
        pinned: false,
        last_state_change_message_uuid: Some("uuid-L".into()),
        prev_state_change_message_uuid: Some("uuid-P".into()),
    };

    let state = state_with_session(session);

    // Run one poller cycle — no state change, so anchors must stay put.
    state_poller::poll_state_shared(&state);

    let guard = state.lock().unwrap();
    let s = guard.sessions.get("poller-idem-sess").unwrap();

    assert_eq!(
        s.prev_state_change_message_uuid.as_deref(),
        Some("uuid-P"),
        "prev anchor must not change when state is unchanged"
    );
    assert_eq!(
        s.last_state_change_message_uuid.as_deref(),
        Some("uuid-L"),
        "last anchor must not change when state is unchanged"
    );
}
