use botsignal::process_discovery::{
    CandidateSession, ProcessInfo, deduplicate_sessions, encode_path, filter_sessions_by_time,
    match_encoded_path,
};
use std::time::{Duration, SystemTime};

// ---------------------------------------------------------------------------
// Encoded-path fallback tests
// ---------------------------------------------------------------------------

// @spec DISC-007
#[test]
fn encode_path_replaces_slashes_and_underscores_with_dashes() {
    // /Users/jared/my_project  →  -Users-jared-my-project
    let encoded = encode_path("/Users/jared/my_project");
    assert_eq!(encoded, "-Users-jared-my-project");
}

// @spec DISC-007
#[test]
fn encode_path_handles_no_special_characters() {
    let encoded = encode_path("simple");
    assert_eq!(encoded, "simple");
}

// @spec DISC-007
#[test]
fn encode_path_handles_consecutive_slashes() {
    let encoded = encode_path("/a//b");
    assert_eq!(encoded, "-a--b");
}

// @spec DISC-007
#[test]
fn match_encoded_path_returns_true_for_matching_dir() {
    // Simulate: CWD = /Users/jared/my_project, dir name = -Users-jared-my-project
    assert!(match_encoded_path(
        "/Users/jared/my_project",
        "-Users-jared-my-project"
    ));
}

// @spec DISC-007
#[test]
fn match_encoded_path_returns_false_for_non_matching_dir() {
    assert!(!match_encoded_path(
        "/Users/jared/my_project",
        "-Users-jared-other-project"
    ));
}

// @spec DISC-007
#[test]
fn match_encoded_path_handles_trailing_slash() {
    // Trailing slash on CWD should still match the encoded directory name
    assert!(match_encoded_path(
        "/Users/jared/my_project/",
        "-Users-jared-my-project-"
    ));
}

// ---------------------------------------------------------------------------
// Temporal filtering tests
// ---------------------------------------------------------------------------

// @spec DISC-008
#[test]
fn filter_sessions_by_time_includes_recent_sessions() {
    let now = SystemTime::now();
    let process_start = now - Duration::from_secs(10);

    // Session modified 2 seconds ago → after (process_start - 5s), should be included
    let sessions = vec![CandidateSession {
        session_id: "recent-sess".into(),
        transcript_path: "/tmp/recent.jsonl".into(),
        last_modified: now - Duration::from_secs(2),
    }];

    let filtered = filter_sessions_by_time(&sessions, process_start, 5);
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].session_id, "recent-sess");
}

// @spec DISC-008
#[test]
fn filter_sessions_by_time_excludes_stale_sessions() {
    let now = SystemTime::now();
    let process_start = now - Duration::from_secs(10);

    // Session modified 60 seconds ago → before (process_start - 5s = now - 15s), should be excluded
    let sessions = vec![CandidateSession {
        session_id: "stale-sess".into(),
        transcript_path: "/tmp/stale.jsonl".into(),
        last_modified: now - Duration::from_secs(60),
    }];

    let filtered = filter_sessions_by_time(&sessions, process_start, 5);
    assert!(filtered.is_empty(), "stale session should be excluded");
}

// @spec DISC-008
#[test]
fn filter_sessions_by_time_boundary_exactly_at_cutoff_is_excluded() {
    let now = SystemTime::now();
    let process_start = now - Duration::from_secs(10);
    // Cutoff = process_start - 5s = now - 15s
    // Session modified exactly at cutoff → should be excluded (strict "after")
    let cutoff = process_start - Duration::from_secs(5);

    let sessions = vec![CandidateSession {
        session_id: "boundary-sess".into(),
        transcript_path: "/tmp/boundary.jsonl".into(),
        last_modified: cutoff,
    }];

    let filtered = filter_sessions_by_time(&sessions, process_start, 5);
    assert!(
        filtered.is_empty(),
        "session exactly at cutoff should be excluded"
    );
}

// @spec DISC-008
#[test]
fn filter_sessions_by_time_mixed_recent_and_stale() {
    let now = SystemTime::now();
    let process_start = now - Duration::from_secs(10);

    let sessions = vec![
        CandidateSession {
            session_id: "fresh".into(),
            transcript_path: "/tmp/fresh.jsonl".into(),
            last_modified: now - Duration::from_secs(1),
        },
        CandidateSession {
            session_id: "old".into(),
            transcript_path: "/tmp/old.jsonl".into(),
            last_modified: now - Duration::from_secs(120),
        },
        CandidateSession {
            session_id: "also-fresh".into(),
            transcript_path: "/tmp/also-fresh.jsonl".into(),
            last_modified: now - Duration::from_secs(8),
        },
    ];

    let filtered = filter_sessions_by_time(&sessions, process_start, 5);
    assert_eq!(filtered.len(), 2);
    let ids: Vec<&str> = filtered.iter().map(|s| s.session_id.as_str()).collect();
    assert!(ids.contains(&"fresh"));
    assert!(ids.contains(&"also-fresh"));
}

// ---------------------------------------------------------------------------
// Deduplication tests
// ---------------------------------------------------------------------------

// @spec DISC-009
#[test]
fn deduplicate_newer_process_claims_shared_session() {
    let now = SystemTime::now();

    let older_process = ProcessInfo {
        pid: 100,
        parent_pid: None,
        cwd: "/home/user/project".into(),
        start_time: now - Duration::from_secs(60),
    };
    let newer_process = ProcessInfo {
        pid: 200,
        parent_pid: None,
        cwd: "/home/user/project".into(),
        start_time: now - Duration::from_secs(5),
    };

    // Both processes match the same candidate session
    let sessions = vec![CandidateSession {
        session_id: "shared-sess".into(),
        transcript_path: "/tmp/shared.jsonl".into(),
        last_modified: now - Duration::from_secs(1),
    }];

    // Processes sorted newest-first internally by deduplicate_sessions
    let results = deduplicate_sessions(
        &[older_process, newer_process],
        &[sessions.clone(), sessions],
    );

    // Newer process (pid 200) should claim the session
    let newer_match = results.iter().find(|r| r.pid == 200);
    assert!(newer_match.is_some(), "newer process should have a match");
    assert_eq!(
        newer_match.unwrap().session_id.as_deref(),
        Some("shared-sess")
    );

    // Older process (pid 100) should get no session
    let older_match = results.iter().find(|r| r.pid == 100);
    assert!(
        older_match.is_some(),
        "older process should appear in results"
    );
    assert!(
        older_match.unwrap().session_id.is_none(),
        "older process should not claim the already-taken session"
    );
}

// @spec DISC-009
#[test]
fn deduplicate_distinct_sessions_one_to_one() {
    let now = SystemTime::now();

    let proc_a = ProcessInfo {
        pid: 10,
        parent_pid: None,
        cwd: "/project-a".into(),
        start_time: now - Duration::from_secs(30),
    };
    let proc_b = ProcessInfo {
        pid: 20,
        parent_pid: None,
        cwd: "/project-b".into(),
        start_time: now - Duration::from_secs(15),
    };

    let sessions_a = vec![CandidateSession {
        session_id: "sess-a".into(),
        transcript_path: "/tmp/a.jsonl".into(),
        last_modified: now - Duration::from_secs(2),
    }];
    let sessions_b = vec![CandidateSession {
        session_id: "sess-b".into(),
        transcript_path: "/tmp/b.jsonl".into(),
        last_modified: now - Duration::from_secs(3),
    }];

    let results = deduplicate_sessions(&[proc_a, proc_b], &[sessions_a, sessions_b]);

    let match_a = results.iter().find(|r| r.pid == 10).unwrap();
    let match_b = results.iter().find(|r| r.pid == 20).unwrap();

    assert_eq!(match_a.session_id.as_deref(), Some("sess-a"));
    assert_eq!(match_b.session_id.as_deref(), Some("sess-b"));
}

// @spec DISC-010
#[test]
fn deduplicate_no_sessions_yields_no_matches() {
    let now = SystemTime::now();

    let proc = ProcessInfo {
        pid: 42,
        parent_pid: None,
        cwd: "/lonely".into(),
        start_time: now - Duration::from_secs(10),
    };

    let results = deduplicate_sessions(&[proc], &[vec![]]);

    assert_eq!(results.len(), 1);
    assert!(
        results[0].session_id.is_none(),
        "process with no candidate sessions should have no match"
    );
}

// @spec DISC-009,DISC-010
#[test]
fn deduplicate_session_not_reused_across_processes() {
    let now = SystemTime::now();

    // Three processes, two sharing the same CWD, one session available
    let p1 = ProcessInfo {
        pid: 1,
        parent_pid: None,
        cwd: "/shared".into(),
        start_time: now - Duration::from_secs(100),
    };
    let p2 = ProcessInfo {
        pid: 2,
        parent_pid: None,
        cwd: "/shared".into(),
        start_time: now - Duration::from_secs(50),
    };
    let p3 = ProcessInfo {
        pid: 3,
        parent_pid: None,
        cwd: "/shared".into(),
        start_time: now - Duration::from_secs(5),
    };

    let sess = vec![CandidateSession {
        session_id: "only-one".into(),
        transcript_path: "/tmp/only.jsonl".into(),
        last_modified: now - Duration::from_secs(1),
    }];

    let results = deduplicate_sessions(&[p1, p2, p3], &[sess.clone(), sess.clone(), sess]);

    // Only the newest process (pid 3) should claim the session
    let claimed: Vec<_> = results.iter().filter(|r| r.session_id.is_some()).collect();
    assert_eq!(
        claimed.len(),
        1,
        "only one process should claim the session"
    );
    assert_eq!(claimed[0].pid, 3, "newest process should win");
}
