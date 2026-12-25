mod common;

use botsignal::models::{AppState, Session, State};
use botsignal::process_discovery::{ProcessInfo, claude_processes_in};
use botsignal::reaper::{listing_report, resolve_cwds, run_sweep, run_sweep_shared, sweep_listing};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

/// Helper: create a Session with the given id and cwd, and no pid.
fn make_session(id: &str, cwd: &str) -> Session {
    Session {
        cwd: Some(cwd.to_string()),
        ..common::session(id)
    }
}

/// Helper: build a Session from its wire form, for records carrying a `pid`.
fn session_from_json(record: Value) -> Session {
    serde_json::from_value(record).unwrap()
}

/// Helper: create a ProcessInfo with the given pid and cwd.
fn make_process(pid: u32, cwd: &str) -> ProcessInfo {
    ProcessInfo {
        pid,
        parent_pid: None,
        cwd: cwd.to_string(),
        start_time: SystemTime::now(),
    }
}

/// Helper: create a directory and a symlink to it, returning the link's path and
/// the directory's canonical path. Both last as long as the returned `TempDir`.
fn symlinked_dir() -> (tempfile::TempDir, String, String) {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().canonicalize().unwrap().join("real");
    let link = dir.path().join("link");
    std::fs::create_dir(&real).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let text = |p: &std::path::Path| p.to_str().unwrap().to_string();
    let (link, real) = (text(&link), text(&real));
    (dir, link, real)
}

/// Helper: build shared state pre-loaded with sessions.
fn state_with_sessions(sessions: Vec<Session>) -> AppState {
    let mut state = State::with_platform(botsignal::platform::NoopPlatform);
    for s in sessions {
        state.sessions.insert(s.session_id.clone(), s);
    }
    Arc::new(Mutex::new(state))
}

/// Helper: run one sweep over the sessions and return the ids it found stale, sorted.
fn stale_after_one_sweep(sessions: Vec<Session>, processes: &[ProcessInfo]) -> Vec<String> {
    let state = state_with_sessions(sessions);
    run_sweep_shared(&state, processes);
    let mut stale: Vec<String> = state
        .lock()
        .unwrap()
        .stale_candidates
        .iter()
        .cloned()
        .collect();
    stale.sort();
    stale
}

// ---------------------------------------------------------------------------
// Sessions with no pid: judged by working directory
// ---------------------------------------------------------------------------

// @spec REAP-004, REAP-005
#[test]
fn pidless_session_is_alive_only_while_a_process_runs_in_its_directory() {
    let stale = stale_after_one_sweep(
        vec![
            make_session("sess-1", "/home/user/project-a"),
            make_session("sess-2", "/home/user/project-b"),
        ],
        &[make_process(100, "/home/user/project-a")],
    );
    assert_eq!(stale, ["sess-2"]);
}

// @spec REAP-005
#[test]
fn pidless_sessions_are_all_alive_when_every_directory_has_a_process() {
    let stale = stale_after_one_sweep(
        vec![
            make_session("sess-1", "/home/user/project-a"),
            make_session("sess-2", "/home/user/project-b"),
        ],
        &[
            make_process(100, "/home/user/project-a"),
            make_process(101, "/home/user/project-b"),
        ],
    );
    assert!(stale.is_empty(), "got stale: {stale:?}");
}

// @spec REAP-005
#[test]
fn pidless_session_is_kept_alive_by_a_process_another_session_holds() {
    let stale = stale_after_one_sweep(
        vec![
            make_session("pidless", "/home/user/project"),
            session_from_json(json!({"session_id": "owner", "pid": 100, "cwd": "/elsewhere"})),
        ],
        &[make_process(100, "/home/user/project")],
    );
    assert!(stale.is_empty(), "got stale: {stale:?}");
}

// @spec REAP-006
#[test]
fn session_with_neither_pid_nor_cwd_is_stale() {
    let stale = stale_after_one_sweep(
        vec![common::session("unidentified")],
        &[make_process(100, "/home/user/project")],
    );
    assert_eq!(stale, ["unidentified"]);
}

// ---------------------------------------------------------------------------
// Sessions with a pid: the pid decides both ways
// ---------------------------------------------------------------------------

// @spec REAP-018
#[test]
fn session_whose_pid_is_running_is_alive_whatever_its_cwd() {
    let stale = stale_after_one_sweep(
        vec![
            session_from_json(json!({"session_id": "other-cwd", "pid": 100, "cwd": "/not/here"})),
            session_from_json(json!({"session_id": "no-cwd", "pid": 100})),
        ],
        &[make_process(100, "/home/user/project")],
    );
    assert!(stale.is_empty(), "got stale: {stale:?}");
}

// @spec REAP-018, REAP-019
#[test]
fn dead_session_is_reaped_while_its_sibling_in_the_same_directory_stays() {
    let state = state_with_sessions(vec![
        session_from_json(json!({"session_id": "dead", "pid": 100, "cwd": "/home/user/project"})),
        session_from_json(json!({"session_id": "live", "pid": 200, "cwd": "/home/user/project"})),
    ]);
    let processes = [make_process(200, "/home/user/project")];
    run_sweep_shared(&state, &processes);
    run_sweep_shared(&state, &processes);

    let state = state.lock().unwrap();
    let remaining: Vec<&String> = state.sessions.keys().collect();
    assert_eq!(remaining, ["live"]);
}

// ---------------------------------------------------------------------------
// Comparing directories: canonical paths
// ---------------------------------------------------------------------------

// @spec REAP-020, REAP-022
#[test]
fn symlinked_cwd_matches_the_resolved_directory_and_is_not_rewritten() {
    // The kernel reports the real directory for a process started in a symlink.
    let (_dir, link, real) = symlinked_dir();
    let state = state_with_sessions(vec![make_session("sess-1", &link)]);
    run_sweep_shared(&state, &[make_process(100, &real)]);

    let state = state.lock().unwrap();
    assert!(state.stale_candidates.is_empty(), "{link} is {real}");
    assert_eq!(state.sessions["sess-1"].cwd.as_deref(), Some(&*link));
}

// @spec REAP-020
#[test]
fn a_process_directory_is_canonicalized_too() {
    let (_dir, link, real) = symlinked_dir();
    let stale = stale_after_one_sweep(
        vec![make_session("sess-1", &real)],
        &[make_process(100, &link)],
    );
    assert!(stale.is_empty(), "got stale: {stale:?}");
}

// @spec REAP-020
#[test]
fn trailing_slash_does_not_prevent_a_match() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().canonicalize().unwrap();
    let real = real.to_str().unwrap();
    let stale = stale_after_one_sweep(
        vec![make_session("sess-1", &format!("{real}/"))],
        &[make_process(100, real)],
    );
    assert!(stale.is_empty(), "got stale: {stale:?}");
}

// @spec REAP-020
#[test]
fn letter_case_matches_exactly_when_the_filesystem_says_it_is_one_directory() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().canonicalize().unwrap().join("Project");
    std::fs::create_dir(&real).unwrap();
    let respelled = real.with_file_name("project");
    let same_directory = respelled.exists(); // false on a case-sensitive volume

    let stale = stale_after_one_sweep(
        vec![make_session("sess-1", respelled.to_str().unwrap())],
        &[make_process(100, real.to_str().unwrap())],
    );
    assert_eq!(stale.is_empty(), same_directory);
}

// @spec REAP-020
#[test]
fn unresolvable_paths_are_compared_as_recorded() {
    let stale = stale_after_one_sweep(
        vec![
            make_session("same", "/no/such/dir"),
            make_session("respelled", "/no/such/dir/"),
        ],
        &[make_process(100, "/no/such/dir")],
    );
    assert_eq!(stale, ["respelled"]);
}

// @spec REAP-020
#[test]
fn relative_cwd_is_not_resolved_against_the_daemons_directory() {
    let here = std::env::current_dir().unwrap().canonicalize().unwrap();
    let stale = stale_after_one_sweep(
        vec![make_session("relative", ".")],
        &[make_process(100, here.to_str().unwrap())],
    );
    assert_eq!(stale, ["relative"]);
}

/// The locked part of a sweep compares only the canonical paths it is handed, so
/// all canonicalization happens in `resolve_cwds`, which runs unlocked.
// @spec REAP-021
#[test]
fn the_locked_sweep_does_no_canonicalization_of_its_own() {
    let (_dir, link, real) = symlinked_dir();
    let processes = [make_process(100, &real)];
    let sweep_with = |resolved| {
        let mut state = State::with_platform(botsignal::platform::NoopPlatform);
        state
            .sessions
            .insert("sess-1".into(), make_session("sess-1", &link));
        run_sweep(&mut state, &processes, &resolved);
        state.stale_candidates.is_empty()
    };
    assert!(!sweep_with(Default::default()), "resolved {link} by itself");
    assert!(sweep_with(resolve_cwds([link.as_str(), real.as_str()])));
}

// ---------------------------------------------------------------------------
// First stale detection does NOT remove session (grace period)
// The first sweep marks a session as a stale candidate but does not remove it.
// ---------------------------------------------------------------------------
// @spec REAP-008
#[test]
fn first_stale_detection_does_not_remove_session() {
    let state = state_with_sessions(vec![make_session("sess-1", "/home/user/project-a")]);

    // No running processes — sess-1 is stale
    let processes = vec![];

    run_sweep_shared(&state, &processes);
    let state = state.lock().unwrap();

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
// Second consecutive stale detection removes session
// ---------------------------------------------------------------------------
// @spec REAP-009
#[test]
fn second_consecutive_stale_detection_removes_session() {
    let state = state_with_sessions(vec![make_session("sess-1", "/home/user/project-a")]);
    // Pre-seed stale_candidates as if first sweep already ran
    state
        .lock()
        .unwrap()
        .stale_candidates
        .insert("sess-1".to_string());

    // Still no running processes — second consecutive detection
    let processes = vec![];

    run_sweep_shared(&state, &processes);
    let state = state.lock().unwrap();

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
// Session recovers between sweeps — clears stale candidate
// ---------------------------------------------------------------------------
// @spec REAP-010
#[test]
fn session_recovery_clears_stale_candidate() {
    let state = state_with_sessions(vec![make_session("sess-1", "/home/user/project-a")]);
    // sess-1 was marked stale on the previous sweep
    state
        .lock()
        .unwrap()
        .stale_candidates
        .insert("sess-1".to_string());

    // Now a matching process appears again
    let processes = vec![make_process(200, "/home/user/project-a")];

    run_sweep_shared(&state, &processes);
    let state = state.lock().unwrap();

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
// Failed process listings
// ---------------------------------------------------------------------------

/// Pins discovery's decision that a failed listing is distinguishable from one
/// without Claude processes (DISC-030, DISC-031). The listing comes from
/// discovery: a `System` that was never refreshed is what sysinfo leaves behind
/// when it cannot read the process table.
// @spec REAP-023
#[test]
fn failed_listings_remove_nothing_and_leave_strikes_alone() {
    let state = state_with_sessions(vec![
        make_session("struck", "/gone"),
        make_session("unstruck", "/home/user/project"),
    ]);
    state
        .lock()
        .unwrap()
        .stale_candidates
        .insert("struck".to_string());

    let failed = claude_processes_in(&sysinfo::System::new());
    let log = debug_log_of(|| {
        for _ in 0..3 {
            sweep_listing(&state, failed.as_deref());
        }
    });

    let state = state.lock().unwrap();
    let mut ids: Vec<&String> = state.sessions.keys().collect();
    ids.sort();
    assert_eq!(ids, ["struck", "unstruck"]);
    let strikes: Vec<&String> = state.stale_candidates.iter().collect();
    assert_eq!(strikes, ["struck"]);
    assert!(log.is_empty(), "a skipped sweep logged {log:#?}");
}

// @spec REAP-024
#[test]
fn a_strike_from_before_a_skipped_sweep_still_counts_after_it() {
    let state = state_with_sessions(vec![
        make_session("dead", "/gone"),
        make_session("back", "/home/user/project"),
    ]);
    sweep_listing(&state, Some(&[]));
    assert_eq!(state.lock().unwrap().stale_candidates.len(), 2);

    sweep_listing(&state, None);
    assert_eq!(state.lock().unwrap().sessions.len(), 2, "removed on a skip");

    sweep_listing(&state, Some(&[make_process(1, "/home/user/project")]));
    let state = state.lock().unwrap();
    let ids: Vec<&String> = state.sessions.keys().collect();
    assert_eq!(ids, ["back"]);
    assert!(state.stale_candidates.is_empty());
}

// @spec REAP-025, REAP-026, REAP-027
#[test]
fn listing_failures_are_reported_when_they_start_and_when_they_stop() {
    let started = listing_report(false, true).expect("start of failures not reported");
    assert!(
        started.contains("process table could not be read"),
        "{started}"
    );
    assert!(
        started.contains("stale sessions are not being removed"),
        "{started}"
    );

    let stopped = listing_report(true, false).expect("recovery not reported");
    assert!(
        stopped.contains("process table can be read again"),
        "{stopped}"
    );
    assert!(
        stopped.contains("stale sessions are being removed again"),
        "{stopped}"
    );

    assert_eq!(listing_report(true, true), None);
    assert_eq!(listing_report(false, false), None);
}

// ---------------------------------------------------------------------------
// Stale session removal is logged at info level
// Uses tracing's test support to capture log output.
// ---------------------------------------------------------------------------
// @spec REAP-013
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

    let state = state_with_sessions(vec![make_session("sess-logged", "/tmp/gone")]);
    state
        .lock()
        .unwrap()
        .stale_candidates
        .insert("sess-logged".to_string());

    let processes = vec![];

    run_sweep_shared(&state, &processes);

    // The session should have been removed
    assert!(!state.lock().unwrap().sessions.contains_key("sess-logged"));

    // Verify that an info-level log was emitted mentioning the session_id
    let captured = log_buffer.lock().unwrap();
    let log_output = String::from_utf8_lossy(&captured);
    assert!(
        log_output.contains("sess-logged"),
        "Info log should mention the removed session_id, got: {}",
        log_output
    );
}

/// Helper: run one sweep and return its debug log lines.
fn debug_log_of_one_sweep(sessions: Vec<Session>, processes: &[ProcessInfo]) -> Vec<String> {
    let state = state_with_sessions(sessions);
    debug_log_of(|| run_sweep_shared(&state, processes))
}

/// Helper: run `action` and return the debug log lines it emits.
fn debug_log_of(action: impl FnOnce()) -> Vec<String> {
    let buffer = Arc::new(Mutex::new(Vec::<u8>::new()));
    let writer = buffer.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || LogCapture(writer.clone()))
        .with_max_level(tracing::Level::DEBUG)
        .with_ansi(false)
        .finish();
    tracing::subscriber::with_default(subscriber, action);
    let bytes = buffer.lock().unwrap();
    String::from_utf8_lossy(&bytes)
        .lines()
        .map(str::to_string)
        .collect()
}

// @spec REAP-014
#[test]
fn each_sweep_logs_the_enumerated_processes_once_even_with_no_sessions() {
    let (_dir, link, real) = symlinked_dir();
    let processes = [
        make_process(4242, &link),
        make_process(4343, "/no/such/dir"),
    ];
    for sessions in [
        vec![],
        vec![make_session("a", "/x"), make_session("b", "/y")],
    ] {
        let log = debug_log_of_one_sweep(sessions, &processes);
        let snapshots: Vec<&String> = log
            .iter()
            .filter(|l| l.contains("4242") && l.contains("4343"))
            .collect();
        assert_eq!(snapshots.len(), 1, "expected one snapshot line in {log:#?}");
        let line = snapshots[0];
        assert!(line.contains("DEBUG"), "{line}");
        assert!(line.contains("process_count=2"), "{line}");
        assert!(line.contains(&real), "canonical cwd missing: {line}");
        assert!(line.contains("/no/such/dir"), "{line}");
    }
}

// @spec REAP-016
#[test]
fn each_session_logs_what_decided_its_liveness() {
    let log = debug_log_of_one_sweep(
        vec![
            session_from_json(json!({"session_id": "by-pid", "pid": 4242, "cwd": "/recorded"})),
            make_session("by-cwd", "/gone"),
            common::session("by-none"),
        ],
        &[make_process(4242, "/home/user/project")],
    );
    for (id, expected) in [
        (
            "by-pid",
            vec!["4242", "/recorded", "decided_by=\"pid\"", "alive=true"],
        ),
        (
            "by-cwd",
            vec!["pid=None", "/gone", "decided_by=\"cwd\"", "alive=false"],
        ),
        (
            "by-none",
            vec!["pid=None", "cwd=None", "decided_by=\"none\"", "alive=false"],
        ),
    ] {
        let line = log
            .iter()
            .find(|l| l.contains(&format!("session_id={id}")))
            .unwrap_or_else(|| panic!("no line for {id} in {log:#?}"));
        assert!(line.contains("DEBUG"), "{line}");
        for part in expected {
            assert!(line.contains(part), "missing {part}: {line}");
        }
    }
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
