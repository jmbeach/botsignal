use botsignal::models::{Session, State, StateEvent};
use botsignal::state_poller;
use std::io::Write;
use std::sync::{Arc, Mutex};

/// Helper: create a Session with the given id, optional transcript path, and
/// current state. The `last_state_change_message_uuid` field is left as `None`.
fn make_session(id: &str, transcript_path: Option<&str>, current_state: Option<&str>) -> Session {
    Session {
        session_id: id.to_string(),
        transcript_path: transcript_path.map(|s| s.to_string()),
        cwd: Some("/tmp/test".to_string()),
        permission_mode: None,
        tmux_pane: None,
        terminal_app: None,
        current_state: current_state.map(|s| s.to_string()),
        last_lines: None,
        last_updated: None,
        branch: None,
        tmux_session_name: None,
        tmux_window_name: None,
        pinned: false,
        // The field does not yet exist on Session; this will fail to compile
        // until the implementation adds it — that is the intended TDD behavior.
        last_state_change_message_uuid: None,
    }
}

/// Helper: build State pre-loaded with sessions.
fn state_with_sessions(sessions: Vec<Session>) -> State {
    let mut state = State::with_platform(botsignal::platform::NoopPlatform);
    for s in sessions {
        state.sessions.insert(s.session_id.clone(), s);
    }
    state
}

// ---------------------------------------------------------------------------
// Test 5: state poller updates anchor when inferred state changes
// @spec SESS-001
// When the state poller detects that the inferred current_state of a session
// differs from its stored value, the session's last_state_change_message_uuid
// SHALL be updated to the uuid of the last uuid-bearing transcript entry before
// the broadcast is sent.
// ---------------------------------------------------------------------------
#[test]
fn state_poller_updates_anchor_on_state_change() {
    // @spec SESS-001
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("transcript.jsonl");

    let expected_uuid = "deadbeef-dead-dead-dead-deaddeadbeef";

    // Write a transcript with a uuid-bearing entry followed by an end_turn
    // assistant message (also with a uuid) so the state infers as "idle".
    // The last uuid-bearing entry is the assistant entry — that is the expected anchor.
    let mut f = std::fs::File::create(&path).unwrap();
    writeln!(
        f,
        r#"{{"type":"user","uuid":"00000000-0000-0000-0000-000000000001","message":{{"content":"hello"}}}}"#
    )
    .unwrap();
    writeln!(
        f,
        r#"{{"type":"assistant","uuid":"{uuid}","message":{{"stop_reason":"end_turn","content":[]}}}}"#,
        uuid = expected_uuid
    )
    .unwrap();
    f.flush().unwrap();

    // Session currently believes it is "active"; poller should flip it to "idle"
    // and set last_state_change_message_uuid to expected_uuid.
    let mut session = make_session("sess-anchor", Some(path.to_str().unwrap()), Some("active"));
    // Force mtime check to pass by using a far-past last_updated
    session.last_updated = Some("2000-01-01T00:00:00+00:00".to_string());

    let state: botsignal::models::AppState =
        Arc::new(Mutex::new(state_with_sessions(vec![session])));

    let mut rx = state.lock().unwrap().broadcast_tx.subscribe();

    state_poller::poll_state_shared(&state);

    // Verify state flipped to "idle"
    let guard = state.lock().unwrap();
    let s = guard.sessions.get("sess-anchor").unwrap();
    assert_eq!(
        s.current_state.as_deref(),
        Some("idle"),
        "state should have been updated to idle"
    );

    // Verify anchor was set to the uuid of the last uuid-bearing transcript entry
    assert_eq!(
        s.last_state_change_message_uuid.as_deref(),
        Some(expected_uuid),
        "last_state_change_message_uuid should be updated to the last transcript uuid on state change"
    );
    drop(guard);

    // A SessionUpdated broadcast should have been emitted carrying the new anchor
    match rx.try_recv() {
        Ok(StateEvent::SessionUpdated { session }) => {
            assert_eq!(session.session_id, "sess-anchor");
            assert_eq!(session.current_state.as_deref(), Some("idle"));
            assert_eq!(
                session.last_state_change_message_uuid.as_deref(),
                Some(expected_uuid),
                "broadcast session should carry the updated anchor uuid"
            );
        }
        other => panic!("Expected SessionUpdated, got {:?}", other),
    }
}
