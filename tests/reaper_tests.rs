use botsignal::models::{Session, State};
use botsignal::process_discovery::ProcessInfo;
use botsignal::reaper::{check_session_liveness, run_sweep};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

/// Helper: create a Session with the given id and cwd.
fn make_session(id: &str, cwd: &str) -> Session {
    Session {
        session_id: id.to_string(),
        cwd: Some(cwd.to_string()),
        transcript_path: None,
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
    }
}

/// Helper: create a ProcessInfo with the given pid and cwd.
fn make_process(pid: u32, cwd: &str) -> ProcessInfo {
    ProcessInfo {
        pid,
        parent_pid: None,
        cwd: Some(cwd.to_string()),
        start_time: SystemTime::now(),
    }
}

/// Helper: build a State pre-loaded with sessions.
fn state_with_sessions(sessions: Vec<Session>) -> State {
    let mut state = State::with_platform(botsignal::platform::NoopPlatform);
    for s in sessions {
        state.sessions.insert(s.session_id.clone(), s);
    }
    state
}

// ---------------------------------------------------------------------------
// Test 1: check_session_liveness identifies stale sessions by CWD
// Sessions whose CWD doesn't match any running process should be stale.
// ---------------------------------------------------------------------------
#[test]
fn check_session_liveness_detects_stale_sessions() {
    let sessions: HashMap<String, Session> = [
        make_session("sess-1", "/home/user/project-a"),
        make_session("sess-2", "/home/user/project-b"),
    ]
    .into_iter()
    .map(|s| (s.session_id.clone(), s))
    .collect();

    // Only one process running, in project-a. sess-2 should be stale.
    let processes = vec![make_process(100, "/home/user/project-a")];

    let stale_ids = check_session_liveness(&sessions, &processes);

    assert!(stale_ids.contains(&"sess-2".to_string()));
    assert!(!stale_ids.contains(&"sess-1".to_string()));
}

// ---------------------------------------------------------------------------
// Test 2: check_session_liveness retains sessions with matching CWD
// ---------------------------------------------------------------------------
#[test]
fn check_session_liveness_retains_live_sessions() {
    let sessions: HashMap<String, Session> = [
        make_session("sess-1", "/home/user/project-a"),
        make_session("sess-2", "/home/user/project-b"),
    ]
    .into_iter()
    .map(|s| (s.session_id.clone(), s))
    .collect();

    // Both cwds have running processes — nothing should be stale.
    let processes = vec![
        make_process(100, "/home/user/project-a"),
        make_process(101, "/home/user/project-b"),
    ];

    let stale_ids = check_session_liveness(&sessions, &processes);

    assert!(stale_ids.is_empty(), "No sessions should be stale when all CWDs have matching processes");
}

// ---------------------------------------------------------------------------
// Test 3: First stale detection does NOT remove session (grace period)
// The first sweep marks a session as a stale candidate but does not remove it.
// ---------------------------------------------------------------------------
#[test]
fn first_stale_detection_does_not_remove_session() {
    let mut state = state_with_sessions(vec![
        make_session("sess-1", "/home/user/project-a"),
    ]);

    // No running processes — sess-1 is stale
    let processes = vec![];

    run_sweep(&mut state, &processes);

    // Session should still exist (grace period)
    assert!(
        state.sessions.contains_key("sess-1"),
        "Session should NOT be removed on first stale detection"
    );
    // But it should be recorded as a stale candidate
    assert!(
        state.stale_candidates.contains("sess-1"),
        "Session should be marked as a stale candidate"
    );
}

// ---------------------------------------------------------------------------
// Test 4: Second consecutive stale detection removes session
// ---------------------------------------------------------------------------
#[test]
fn second_consecutive_stale_detection_removes_session() {
    let mut state = state_with_sessions(vec![
        make_session("sess-1", "/home/user/project-a"),
    ]);
    // Pre-seed stale_candidates as if first sweep already ran
    state.stale_candidates.insert("sess-1".to_string());

    // Still no running processes — second consecutive detection
    let processes = vec![];

    run_sweep(&mut state, &processes);

    // Session should now be removed
    assert!(
        !state.sessions.contains_key("sess-1"),
        "Session should be removed after second consecutive stale detection"
    );
    // Candidate should be cleaned up too
    assert!(
        !state.stale_candidates.contains("sess-1"),
        "Stale candidate entry should be cleared after removal"
    );
}

// ---------------------------------------------------------------------------
// Test 5: Session recovers between sweeps — clears stale candidate
// ---------------------------------------------------------------------------
#[test]
fn session_recovery_clears_stale_candidate() {
    let mut state = state_with_sessions(vec![
        make_session("sess-1", "/home/user/project-a"),
    ]);
    // sess-1 was marked stale on the previous sweep
    state.stale_candidates.insert("sess-1".to_string());

    // Now a matching process appears again
    let processes = vec![make_process(200, "/home/user/project-a")];

    run_sweep(&mut state, &processes);

    // Session should still be present
    assert!(
        state.sessions.contains_key("sess-1"),
        "Session should be retained when process reappears"
    );
    // Stale candidate should be cleared
    assert!(
        !state.stale_candidates.contains("sess-1"),
        "Stale candidate should be cleared when session recovers"
    );
}

// ---------------------------------------------------------------------------
// Test 6: Stale session removal is logged at info level
// Uses tracing's test support to capture log output.
// ---------------------------------------------------------------------------
#[test]
fn stale_session_removal_is_logged_at_info_level() {
    // Set up a subscriber that writes to a buffer we can inspect
    let log_buffer = Arc::new(Mutex::new(Vec::<u8>::new()));
    let buffer_clone = log_buffer.clone();

    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || LogCapture(buffer_clone.clone()))
        .with_max_level(tracing::Level::INFO)
        .with_ansi(false)
        .finish();

    let _guard = tracing::subscriber::set_default(subscriber);

    let mut state = state_with_sessions(vec![
        make_session("sess-logged", "/tmp/gone"),
    ]);
    state.stale_candidates.insert("sess-logged".to_string());

    let processes = vec![];

    run_sweep(&mut state, &processes);

    // The session should have been removed
    assert!(!state.sessions.contains_key("sess-logged"));

    // Verify that an info-level log was emitted mentioning the session_id
    let captured = log_buffer.lock().unwrap();
    let log_output = String::from_utf8_lossy(&captured);
    assert!(
        log_output.contains("sess-logged"),
        "Info log should mention the removed session_id, got: {}",
        log_output
    );
}

/// A simple writer that captures output into a shared buffer for log assertions.
struct LogCapture(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for LogCapture {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Helper for tests that require ProcessInfo.cwd to be Option<String>.
// This will FAIL TO COMPILE until ProcessInfo.cwd is changed to Option<String>.
// ---------------------------------------------------------------------------
fn make_process_optional_cwd(pid: u32, cwd: Option<&str>) -> ProcessInfo {
    ProcessInfo {
        pid,
        parent_pid: None,
        cwd: cwd.map(|s| s.to_string()),
        start_time: SystemTime::now(),
    }
}

// ---------------------------------------------------------------------------
// check_session_liveness handles processes with None CWD
// A process with cwd: None should NOT match any session's CWD, so the session
// should be detected as stale.
// This test FAILS until ProcessInfo.cwd is changed from String to Option<String>.
// ---------------------------------------------------------------------------
#[test]
fn check_session_liveness_none_cwd_process_does_not_match_session() {
    let sessions: HashMap<String, Session> = [make_session("sess-1", "/foo")]
        .into_iter()
        .map(|s| (s.session_id.clone(), s))
        .collect();

    // The only running process has an unknown CWD (None). It must not match
    // session "sess-1" whose CWD is "/foo", so the session should be stale.
    let processes = vec![make_process_optional_cwd(42, None)];

    let stale_ids = check_session_liveness(&sessions, &processes);

    assert!(
        stale_ids.contains(&"sess-1".to_string()),
        "Session with cwd '/foo' should be stale when the only process has cwd: None"
    );
}

// ---------------------------------------------------------------------------
// check_session_liveness with Some CWD matching session
// A process with cwd: Some("/foo") should match a session with cwd "/foo",
// so the session must NOT be detected as stale.
// This test FAILS until ProcessInfo.cwd is changed from String to Option<String>.
// ---------------------------------------------------------------------------
#[test]
fn check_session_liveness_some_cwd_matching_session_is_not_stale() {
    let sessions: HashMap<String, Session> = [make_session("sess-1", "/foo")]
        .into_iter()
        .map(|s| (s.session_id.clone(), s))
        .collect();

    // The running process has cwd: Some("/foo") which matches the session.
    let processes = vec![make_process_optional_cwd(42, Some("/foo"))];

    let stale_ids = check_session_liveness(&sessions, &processes);

    assert!(
        !stale_ids.contains(&"sess-1".to_string()),
        "Session with cwd '/foo' should NOT be stale when a process has cwd: Some(\"/foo\")"
    );
}
