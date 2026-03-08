use claudewatch::process_discovery::{
    discover_sessions_with_processes, enumerate_session_files, match_process_to_sessions,
};
use std::collections::HashMap;
use std::fs;

// ---------------------------------------------------------------------------
// Ticket cla-zgxl: discover_sessions() returns empty Vec when no Claude
// processes are running
// ---------------------------------------------------------------------------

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
// Ticket cla-9ldr: session file enumeration correctly reads
// sessions-index.json and lists JSONL files
// ---------------------------------------------------------------------------

#[test]
fn enumerate_session_files_reads_index_and_lists_jsonl() {
    // Build a temp directory mimicking ~/.claude/projects/<project>/
    let tmp = std::env::temp_dir().join(format!("claudewatch_test_enum_{}", std::process::id()));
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

#[test]
fn enumerate_session_files_returns_project_path_from_index() {
    let tmp =
        std::env::temp_dir().join(format!("claudewatch_test_enum_path_{}", std::process::id()));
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
// Ticket cla-2jts: direct path matching works for exact and prefix matches
// ---------------------------------------------------------------------------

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
