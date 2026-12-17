use botsignal::models::{Session, State, StateEvent};
use botsignal::state_poller;
use std::io::Write;
use std::sync::{Arc, Mutex};

/// Helper: create a Session with the given id and optional transcript path.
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
        last_state_change_message_uuid: None,
        prev_state_change_message_uuid: None,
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
// Test 1: Session with no transcript_path is skipped
// ---------------------------------------------------------------------------
// @spec SESS-018
#[test]
fn session_without_transcript_path_is_skipped() {
    let state: botsignal::models::AppState =
        Arc::new(Mutex::new(state_with_sessions(vec![
            make_session("sess-no-path", None, Some("active")),
        ])));

    // poll_state_shared should do nothing — no transcript to check
    state_poller::poll_state_shared(&state);

    let guard = state.lock().unwrap();
    let session = guard.sessions.get("sess-no-path").unwrap();
    assert_eq!(session.current_state.as_deref(), Some("active"));
}

// ---------------------------------------------------------------------------
// Test 2: No updates when state is unchanged — no broadcast emitted
// ---------------------------------------------------------------------------
// @spec SESS-018,WS-009
#[test]
fn no_broadcast_when_state_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("transcript.jsonl");

    // Write a transcript that infers to "idle" (end_turn)
    let line = r#"{"type":"assistant","message":{"stop_reason":"end_turn","content":[]}}"#;
    std::fs::write(&path, format!("{}\n", line)).unwrap();

    let mut session = make_session("sess-1", Some(path.to_str().unwrap()), Some("idle"));
    // Set last_updated to far in the past so mtime check passes
    session.last_updated = Some("2000-01-01T00:00:00+00:00".to_string());

    let state: botsignal::models::AppState =
        Arc::new(Mutex::new(state_with_sessions(vec![session])));

    // Subscribe to broadcasts before polling
    let mut rx = state.lock().unwrap().broadcast_tx.subscribe();

    state_poller::poll_state_shared(&state);

    // No broadcast should have been sent since state didn't change
    assert!(rx.try_recv().is_err(), "No broadcast should be emitted when state is unchanged");
}

// ---------------------------------------------------------------------------
// Test 3: State change detected — session updated + StateChanged broadcast
// ---------------------------------------------------------------------------
// @spec SESS-018,WS-009
#[test]
fn state_change_triggers_broadcast() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("transcript.jsonl");

    // Write a transcript that infers to "idle"
    let line = r#"{"type":"assistant","message":{"stop_reason":"end_turn","content":[]}}"#;
    std::fs::write(&path, format!("{}\n", line)).unwrap();

    let mut session = make_session("sess-1", Some(path.to_str().unwrap()), Some("active"));
    session.last_updated = Some("2000-01-01T00:00:00+00:00".to_string());

    let state: botsignal::models::AppState =
        Arc::new(Mutex::new(state_with_sessions(vec![session])));

    let mut rx = state.lock().unwrap().broadcast_tx.subscribe();

    state_poller::poll_state_shared(&state);

    // Session should now be idle
    let guard = state.lock().unwrap();
    let s = guard.sessions.get("sess-1").unwrap();
    assert_eq!(s.current_state.as_deref(), Some("idle"));
    drop(guard);

    // A SessionUpdated broadcast should have been emitted with full session details
    match rx.try_recv() {
        Ok(StateEvent::SessionUpdated { session }) => {
            assert_eq!(session.session_id, "sess-1");
            assert_eq!(session.current_state.as_deref(), Some("idle"));
        }
        other => panic!("Expected SessionUpdated, got {:?}", other),
    }
}

// ---------------------------------------------------------------------------
// Test 4: Session removed between phases — update safely ignored
// ---------------------------------------------------------------------------
#[test]
fn session_removed_between_phases_is_safe() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("transcript.jsonl");

    let line = r#"{"type":"assistant","message":{"stop_reason":"end_turn","content":[]}}"#;
    std::fs::write(&path, format!("{}\n", line)).unwrap();

    let state: botsignal::models::AppState =
        Arc::new(Mutex::new(state_with_sessions(vec![])));

    // Use the testing helpers to simulate phases manually:
    // Apply an update for a session that doesn't exist in state
    let mtime = chrono::Utc::now().to_rfc3339();
    state_poller::testing::apply_state_updates_pub(
        &state,
        vec![("sess-gone".to_string(), "idle".to_string(), mtime)],
    );

    // Should not panic, session simply not found
    let guard = state.lock().unwrap();
    assert!(!guard.sessions.contains_key("sess-gone"));
}

// ---------------------------------------------------------------------------
// Test 5: Integration — real JSONL file with end_turn → detects idle from active
// ---------------------------------------------------------------------------
// @spec SESS-018,SESS-012
#[test]
fn integration_real_jsonl_detects_idle() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("transcript.jsonl");

    // Simulate a real transcript: user message then assistant end_turn
    let mut f = std::fs::File::create(&path).unwrap();
    writeln!(f, r#"{{"type":"user","message":{{"content":"hello"}}}}"#).unwrap();
    writeln!(
        f,
        r#"{{"type":"assistant","message":{{"stop_reason":"end_turn","content":[{{"type":"text","text":"Hi!"}}]}}}}"#
    )
    .unwrap();
    f.flush().unwrap();

    let mut session = make_session("sess-int", Some(path.to_str().unwrap()), Some("active"));
    session.last_updated = Some("2000-01-01T00:00:00+00:00".to_string());

    let state: botsignal::models::AppState =
        Arc::new(Mutex::new(state_with_sessions(vec![session])));

    state_poller::poll_state_shared(&state);

    let guard = state.lock().unwrap();
    let s = guard.sessions.get("sess-int").unwrap();
    assert_eq!(
        s.current_state.as_deref(),
        Some("idle"),
        "Should detect idle from end_turn transcript"
    );
}

// ---------------------------------------------------------------------------
// Test 6: Optimization — mtime matches last_updated → no re-read
// ---------------------------------------------------------------------------
// @spec SESS-019
#[test]
fn mtime_matches_last_updated_skips_reread() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("transcript.jsonl");

    // Write a transcript that would infer to "idle"
    let line = r#"{"type":"assistant","message":{"stop_reason":"end_turn","content":[]}}"#;
    std::fs::write(&path, format!("{}\n", line)).unwrap();

    // Get the actual mtime and use it as last_updated
    let metadata = std::fs::metadata(&path).unwrap();
    let mtime: chrono::DateTime<chrono::Utc> = metadata.modified().unwrap().into();
    let mtime_str = mtime.to_rfc3339();

    let mut session = make_session("sess-skip", Some(path.to_str().unwrap()), Some("active"));
    session.last_updated = Some(mtime_str);

    let state: botsignal::models::AppState =
        Arc::new(Mutex::new(state_with_sessions(vec![session])));

    let mut rx = state.lock().unwrap().broadcast_tx.subscribe();

    state_poller::poll_state_shared(&state);

    // State should NOT have changed because mtime == last_updated
    let guard = state.lock().unwrap();
    let s = guard.sessions.get("sess-skip").unwrap();
    assert_eq!(
        s.current_state.as_deref(),
        Some("active"),
        "Should not re-read when mtime matches last_updated"
    );
    drop(guard);

    assert!(rx.try_recv().is_err(), "No broadcast when mtime matches last_updated");
}
