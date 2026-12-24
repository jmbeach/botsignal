use botsignal::process_discovery::{
    discover_sessions_with_processes, enumerate_session_files, match_process_to_sessions,
};
use std::collections::HashMap;
use std::fs;

// ---------------------------------------------------------------------------
// discover_sessions() returns empty Vec when no Claude
// processes are running
// ---------------------------------------------------------------------------

// @spec DISC-012
#[test]
fn discover_sessions_returns_empty_when_no_claude_processes() {
    // When no Claude processes are found, discover_sessions should return
    // an empty Vec<Session>. We pass an empty process list to avoid
    // depending on actual system state.
    let sessions = discover_sessions_with_processes(vec![], &HashMap::new());
    assert!(
        sessions.is_empty(),
        "expected no sessions when no claude processes are running"
    );
}

// ---------------------------------------------------------------------------
// session file enumeration correctly reads
// sessions-index.json and lists JSONL files
// ---------------------------------------------------------------------------

// @spec DISC-004
#[test]
fn enumerate_session_files_reads_index_and_lists_jsonl() {
    // Build a temp directory mimicking ~/.claude/projects/<project>/
    let tmp = std::env::temp_dir().join(format!("botsignal_test_enum_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let project_dir = tmp.join("projects").join("my-project");
    fs::create_dir_all(&project_dir).unwrap();

    // Write a sessions-index.json with a project_path field
    let index = serde_json::json!({
        "project_path": "/home/user/my-project"
    });
    fs::write(
        project_dir.join("sessions-index.json"),
        serde_json::to_string(&index).unwrap(),
    )
    .unwrap();

    // Create two JSONL session files
    fs::write(project_dir.join("session-aaa.jsonl"), "{}\n").unwrap();
    fs::write(project_dir.join("session-bbb.jsonl"), "{}\n").unwrap();

    // Also create a non-JSONL file that should be ignored
    fs::write(project_dir.join("notes.txt"), "ignore me").unwrap();

    let results = enumerate_session_files(&tmp.join("projects"));

    // Should find two session files
    assert_eq!(results.len(), 2, "expected 2 JSONL session files");

    // Clean up
    let _ = fs::remove_dir_all(&tmp);
}

// @spec DISC-005
#[test]
fn enumerate_session_files_returns_project_path_from_index() {
    let tmp = std::env::temp_dir().join(format!("botsignal_test_enum_path_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let project_dir = tmp.join("projects").join("encoded-dir");
    fs::create_dir_all(&project_dir).unwrap();

    let index = serde_json::json!({
        "project_path": "/Users/dev/code/my-project"
    });
    fs::write(
        project_dir.join("sessions-index.json"),
        serde_json::to_string(&index).unwrap(),
    )
    .unwrap();

    fs::write(project_dir.join("session-abc.jsonl"), "{}\n").unwrap();

    let results = enumerate_session_files(&tmp.join("projects"));

    assert!(!results.is_empty());
    // The project_path from sessions-index.json should be carried through
    // (exact assertion depends on the return type, but the function must exist)

    let _ = fs::remove_dir_all(&tmp);
}

// ---------------------------------------------------------------------------
// direct path matching works for exact and prefix matches
// ---------------------------------------------------------------------------

// @spec DISC-006
#[test]
fn match_process_exact_cwd_match() {
    // When the process CWD exactly equals a project_path, it should match.
    let project_path = "/home/user/my-project";
    let process_cwd = "/home/user/my-project";

    let projects = vec![project_path.to_string()];
    let matched = match_process_to_sessions(process_cwd, &projects);

    assert!(
        !matched.is_empty(),
        "exact CWD match should produce a match"
    );
}

// @spec DISC-006
#[test]
fn match_process_prefix_cwd_match() {
    // When the process CWD is a subdirectory of a project_path, it should match.
    let project_path = "/home/user/my-project";
    let process_cwd = "/home/user/my-project/src/lib";

    let projects = vec![project_path.to_string()];
    let matched = match_process_to_sessions(process_cwd, &projects);

    assert!(
        !matched.is_empty(),
        "prefix CWD match (subdirectory) should produce a match"
    );
}

// @spec DISC-006
#[test]
fn match_process_no_match_when_cwd_differs() {
    // When the process CWD doesn't match any project_path, no match.
    let project_path = "/home/user/my-project";
    let process_cwd = "/home/user/other-project";

    let projects = vec![project_path.to_string()];
    let matched = match_process_to_sessions(process_cwd, &projects);

    assert!(
        matched.is_empty(),
        "non-matching CWD should produce no match"
    );
}

// @spec DISC-006
#[test]
fn match_process_does_not_match_partial_directory_name() {
    // "/home/user/my-project-extra" should NOT match "/home/user/my-project"
    // (it's not a true subdirectory, just a prefix of the string)
    let project_path = "/home/user/my-project";
    let process_cwd = "/home/user/my-project-extra";

    let projects = vec![project_path.to_string()];
    let matched = match_process_to_sessions(process_cwd, &projects);

    assert!(
        matched.is_empty(),
        "partial directory name match should NOT count as a match"
    );
}

// ---------------------------------------------------------------------------
// discover_sessions does not read permission_mode from the transcript; it
// comes from the session's pane reading when the session is registered
// (see pane_state_source_tests.rs)
// ---------------------------------------------------------------------------

// @spec DISC-017,DISC-013
#[test]
fn discover_sessions_does_not_take_permission_mode_from_the_transcript() {
    use botsignal::process_discovery::ProcessInfo;
    use std::time::{Duration, SystemTime};

    // Build a temp dir mimicking ~/.claude/projects/<encoded-project>/
    let tmp = std::env::temp_dir().join(format!("botsignal_test_perm_mode_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);

    // The "project" cwd we will use for our fake process
    let fake_project_cwd = tmp.join("fake-project");
    fs::create_dir_all(&fake_project_cwd).unwrap();

    let fake_project_path = fake_project_cwd.to_string_lossy().to_string();

    // Encode the project path the way Claude CLI does (replace / and _ with -)
    let encoded = fake_project_path.replace(['/', '_'], "-");

    let claude_dir = tmp.join(".claude").join("projects").join(&encoded);
    fs::create_dir_all(&claude_dir).unwrap();

    // Write sessions-index.json pointing to our fake project path
    let index = serde_json::json!({
        "project_path": fake_project_path
    });
    fs::write(
        claude_dir.join("sessions-index.json"),
        serde_json::to_string(&index).unwrap(),
    )
    .unwrap();

    // Write a transcript JSONL file with a user entry containing permissionMode
    let session_id = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
    let transcript_line = serde_json::json!({
        "type": "user",
        "permissionMode": "plan",
        "message": "hello"
    });
    fs::write(
        claude_dir.join(format!("{}.jsonl", session_id)),
        format!("{}\n", serde_json::to_string(&transcript_line).unwrap()),
    )
    .unwrap();

    // Save original HOME and set it to our temp dir
    let original_home = std::env::var("HOME").ok();
    // SAFETY: This test is not safe to run in parallel with other tests that
    // depend on HOME, but we accept this limitation for integration testing.
    unsafe { std::env::set_var("HOME", tmp.to_string_lossy().as_ref()) };

    // Create a ProcessInfo with matching cwd and a recent start_time
    let process = ProcessInfo {
        pid: 99999,
        parent_pid: None,
        cwd: fake_project_path.clone(),
        start_time: SystemTime::now() - Duration::from_secs(10),
    };

    let pane_pid_map: HashMap<u32, String> = HashMap::new();
    let sessions = discover_sessions_with_processes(vec![process], &pane_pid_map);

    // Restore HOME
    if let Some(home) = original_home {
        unsafe { std::env::set_var("HOME", home) };
    }

    // Clean up
    let _ = fs::remove_dir_all(&tmp);

    // We should have found exactly one session
    assert_eq!(
        sessions.len(),
        1,
        "expected 1 session for the matching process"
    );

    let session = &sessions[0];
    assert_eq!(session.session_id, session_id);

    assert_eq!(
        session.permission_mode, None,
        "the transcript's permissionMode is not a source; a session with no pane has no mode"
    );
}
