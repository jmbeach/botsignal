// Tests for SESS-001: last_state_change_message_uuid initialized on session discovery
//
// These tests FAIL until the implementation adds:
//   - Session.last_state_change_message_uuid field
//   - process_discovery populates last_state_change_message_uuid at startup

use botsignal::process_discovery::{discover_sessions_with_processes, ProcessInfo};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::time::{Duration, SystemTime};

// ---------------------------------------------------------------------------
// Helper: build a realistic Claude-style transcript JSONL
// ---------------------------------------------------------------------------

/// Write JSONL lines to `path`.
fn write_jsonl(path: &std::path::Path, lines: &[serde_json::Value]) {
    let mut f = fs::File::create(path).expect("create jsonl");
    for line in lines {
        writeln!(f, "{}", serde_json::to_string(line).unwrap()).unwrap();
    }
    f.flush().unwrap();
}

// ---------------------------------------------------------------------------
// Test: session discovery initializes anchor to last uuid-bearing entry
// ---------------------------------------------------------------------------

#[test]
fn discover_sessions_initializes_anchor_to_last_uuid_bearing_entry() {
    // @spec SESS-001
    //
    // Scenario: Anchor initialized on session discovery
    // WHEN a session is discovered at daemon startup and its state is inferred
    //      from the transcript
    // THEN session.last_state_change_message_uuid is set to the uuid of the
    //      last uuid-bearing entry in the transcript.

    let expected_anchor = "bbbbbbbb-2222-3333-4444-cccccccccccc";

    let tmp = std::env::temp_dir().join(format!(
        "botsignal_anchor_disc_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);

    let fake_project_cwd = tmp.join("fake-project");
    fs::create_dir_all(&fake_project_cwd).unwrap();
    let fake_project_path = fake_project_cwd.to_string_lossy().to_string();

    let encoded = fake_project_path.replace(['/', '_'], "-");
    let claude_dir = tmp.join(".claude").join("projects").join(&encoded);
    fs::create_dir_all(&claude_dir).unwrap();

    let index = serde_json::json!({ "project_path": fake_project_path });
    fs::write(
        claude_dir.join("sessions-index.json"),
        serde_json::to_string(&index).unwrap(),
    )
    .unwrap();

    let session_id = "11111111-aaaa-bbbb-cccc-dddddddddddd";

    // Transcript: two uuid-bearing entries followed by a uuid-less entry at the tail.
    // Decision 6: anchor must be the last entry WITH a uuid, not the last line.
    let transcript_lines = vec![
        serde_json::json!({
            "type": "user",
            "uuid": "00000000-aaaa-bbbb-cccc-000000000001",
            "message": { "role": "user", "content": "Do something" }
        }),
        serde_json::json!({
            "type": "assistant",
            "uuid": expected_anchor,
            "message": {
                "role": "assistant",
                "content": [{"type": "text", "text": "Done."}],
                "stop_reason": "end_turn"
            }
        }),
        // uuid-less — should NOT become the anchor (Decision 6)
        serde_json::json!({
            "type": "file-history-snapshot",
            "files": []
        }),
    ];

    write_jsonl(
        &claude_dir.join(format!("{}.jsonl", session_id)),
        &transcript_lines,
    );

    let original_home = std::env::var("HOME").ok();
    // SAFETY: not parallel-safe; same pattern used in process_discovery_tests.rs
    unsafe { std::env::set_var("HOME", tmp.to_string_lossy().as_ref()) };

    let process = ProcessInfo {
        pid: 88881,
        parent_pid: None,
        cwd: fake_project_path.clone(),
        start_time: SystemTime::now() - Duration::from_secs(10),
    };

    let pane_pid_map: HashMap<u32, String> = HashMap::new();
    let sessions = discover_sessions_with_processes(vec![process], &pane_pid_map);

    if let Some(home) = original_home {
        unsafe { std::env::set_var("HOME", home) };
    }
    let _ = fs::remove_dir_all(&tmp);

    assert_eq!(sessions.len(), 1, "expected exactly 1 discovered session");

    let session = &sessions[0];
    assert_eq!(session.session_id, session_id);

    // @spec SESS-001 — this field does not yet exist on Session; test fails to compile.
    assert_eq!(
        session.last_state_change_message_uuid.as_deref(),
        Some(expected_anchor),
        "last_state_change_message_uuid should be set to the last uuid-bearing transcript entry on discovery, got: {:?}",
        session.last_state_change_message_uuid
    );
}

// ---------------------------------------------------------------------------
// Test: session discovery with empty transcript → anchor is None
// ---------------------------------------------------------------------------

#[test]
fn discover_sessions_with_empty_transcript_initializes_anchor_to_none() {
    // @spec SESS-001
    //
    // WHEN a session is discovered but its transcript has no entries,
    // THEN last_state_change_message_uuid SHALL be None.

    let tmp = std::env::temp_dir().join(format!(
        "botsignal_anchor_disc_empty_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);

    let fake_project_cwd = tmp.join("fake-empty-project");
    fs::create_dir_all(&fake_project_cwd).unwrap();
    let fake_project_path = fake_project_cwd.to_string_lossy().to_string();

    let encoded = fake_project_path.replace(['/', '_'], "-");
    let claude_dir = tmp.join(".claude").join("projects").join(&encoded);
    fs::create_dir_all(&claude_dir).unwrap();

    let index = serde_json::json!({ "project_path": fake_project_path });
    fs::write(
        claude_dir.join("sessions-index.json"),
        serde_json::to_string(&index).unwrap(),
    )
    .unwrap();

    let session_id = "22222222-aaaa-bbbb-cccc-eeeeeeeeeeee";

    // Empty transcript file.
    write_jsonl(&claude_dir.join(format!("{}.jsonl", session_id)), &[]);

    let original_home = std::env::var("HOME").ok();
    unsafe { std::env::set_var("HOME", tmp.to_string_lossy().as_ref()) };

    let process = ProcessInfo {
        pid: 88882,
        parent_pid: None,
        cwd: fake_project_path.clone(),
        start_time: SystemTime::now() - Duration::from_secs(10),
    };

    let pane_pid_map: HashMap<u32, String> = HashMap::new();
    let sessions = discover_sessions_with_processes(vec![process], &pane_pid_map);

    if let Some(home) = original_home {
        unsafe { std::env::set_var("HOME", home) };
    }
    let _ = fs::remove_dir_all(&tmp);

    assert_eq!(sessions.len(), 1, "expected exactly 1 discovered session");

    let session = &sessions[0];

    // @spec SESS-001
    assert!(
        session.last_state_change_message_uuid.is_none(),
        "last_state_change_message_uuid should be None when transcript is empty on discovery, got: {:?}",
        session.last_state_change_message_uuid
    );
}

// ---------------------------------------------------------------------------
// Test: transcript with only uuid-less entries → anchor is None
// ---------------------------------------------------------------------------

#[test]
fn discover_sessions_with_only_uuid_less_entries_initializes_anchor_to_none() {
    // @spec SESS-001
    //
    // Decision 6: walk back from end-of-file to the most recent entry that has
    // a uuid. If no uuid-bearing entry exists the anchor is None.

    let tmp = std::env::temp_dir().join(format!(
        "botsignal_anchor_disc_nouid_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);

    let fake_project_cwd = tmp.join("fake-nouid-project");
    fs::create_dir_all(&fake_project_cwd).unwrap();
    let fake_project_path = fake_project_cwd.to_string_lossy().to_string();

    let encoded = fake_project_path.replace(['/', '_'], "-");
    let claude_dir = tmp.join(".claude").join("projects").join(&encoded);
    fs::create_dir_all(&claude_dir).unwrap();

    let index = serde_json::json!({ "project_path": fake_project_path });
    fs::write(
        claude_dir.join("sessions-index.json"),
        serde_json::to_string(&index).unwrap(),
    )
    .unwrap();

    let session_id = "33333333-aaaa-bbbb-cccc-ffffffffffff";

    // Transcript with only uuid-less entries.
    let transcript_lines = vec![
        serde_json::json!({ "type": "permission-mode", "mode": "default" }),
        serde_json::json!({ "type": "file-history-snapshot", "files": [] }),
    ];
    write_jsonl(
        &claude_dir.join(format!("{}.jsonl", session_id)),
        &transcript_lines,
    );

    let original_home = std::env::var("HOME").ok();
    unsafe { std::env::set_var("HOME", tmp.to_string_lossy().as_ref()) };

    let process = ProcessInfo {
        pid: 88883,
        parent_pid: None,
        cwd: fake_project_path.clone(),
        start_time: SystemTime::now() - Duration::from_secs(10),
    };

    let pane_pid_map: HashMap<u32, String> = HashMap::new();
    let sessions = discover_sessions_with_processes(vec![process], &pane_pid_map);

    if let Some(home) = original_home {
        unsafe { std::env::set_var("HOME", home) };
    }
    let _ = fs::remove_dir_all(&tmp);

    assert_eq!(sessions.len(), 1, "expected exactly 1 discovered session");

    let session = &sessions[0];

    // @spec SESS-001
    assert!(
        session.last_state_change_message_uuid.is_none(),
        "last_state_change_message_uuid should be None when transcript has no uuid-bearing entries, got: {:?}",
        session.last_state_change_message_uuid
    );
}
