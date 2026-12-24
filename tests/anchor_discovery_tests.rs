use botsignal::process_discovery::{ProcessInfo, discover_sessions_with_processes};
use std::collections::HashMap;
use std::fs;
use std::time::{Duration, SystemTime};

// Both tests point HOME at their own directory, so they take turns.
static HOME_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

// ---------------------------------------------------------------------------
// Test: anchors initialized correctly on session discovery (transcript has UUIDs)
// @spec SESS-001, TRANS-006
// ---------------------------------------------------------------------------
#[test]
fn anchors_initialized_on_session_discovery_with_uuid_entries() {
    let _home = HOME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // @spec SESS-001
    let tmp = std::env::temp_dir().join(format!("botsignal_anchor_uuid_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);

    let fake_project_cwd = tmp.join("fake-project");
    fs::create_dir_all(&fake_project_cwd).unwrap();

    let fake_project_path = fake_project_cwd.to_string_lossy().to_string();
    let encoded = fake_project_path.replace(['/', '_'], "-");

    let claude_dir = tmp.join(".claude").join("projects").join(&encoded);
    fs::create_dir_all(&claude_dir).unwrap();

    let index = serde_json::json!({
        "project_path": fake_project_path
    });
    fs::write(
        claude_dir.join("sessions-index.json"),
        serde_json::to_string(&index).unwrap(),
    )
    .unwrap();

    // Transcript with several entries, two of which carry a "uuid" field.
    // The last uuid-bearing entry has uuid "uuid-Z".
    let session_id = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";
    let lines = [
        serde_json::json!({ "type": "user", "permissionMode": "default", "uuid": "uuid-A" }),
        serde_json::json!({ "type": "file-history-snapshot", "path": "/foo/bar.rs" }),
        serde_json::json!({ "type": "assistant", "uuid": "uuid-Z" }),
    ];
    let content = lines
        .iter()
        .map(|l| serde_json::to_string(l).unwrap())
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    fs::write(claude_dir.join(format!("{}.jsonl", session_id)), content).unwrap();

    let original_home = std::env::var("HOME").ok();
    unsafe { std::env::set_var("HOME", tmp.to_string_lossy().as_ref()) };

    let process = ProcessInfo {
        pid: 99991,
        parent_pid: None,
        cwd: fake_project_path.clone(),
        start_time: SystemTime::now() - Duration::from_secs(10),
    };

    let pane_map: HashMap<u32, String> = HashMap::new();
    let sessions = discover_sessions_with_processes(vec![process], &pane_map);

    if let Some(home) = original_home {
        unsafe { std::env::set_var("HOME", home) };
    }
    let _ = fs::remove_dir_all(&tmp);

    assert_eq!(sessions.len(), 1, "expected exactly one discovered session");

    let session = &sessions[0];
    assert_eq!(
        session.last_state_change_message_uuid,
        Some("uuid-Z".to_string()),
        "last_state_change_message_uuid should be the uuid of the last uuid-bearing entry"
    );
    assert_eq!(
        session.prev_state_change_message_uuid, None,
        "prev_state_change_message_uuid should be None on initial discovery"
    );
}

// ---------------------------------------------------------------------------
// Test: anchors are None when transcript has no uuid-bearing entries
// @spec SESS-001, TRANS-007
// ---------------------------------------------------------------------------
#[test]
fn anchors_are_none_when_transcript_has_no_uuid_entries() {
    let _home = HOME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    // @spec SESS-001
    let tmp = std::env::temp_dir().join(format!("botsignal_anchor_no_uuid_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);

    let fake_project_cwd = tmp.join("no-uuid-project");
    fs::create_dir_all(&fake_project_cwd).unwrap();

    let fake_project_path = fake_project_cwd.to_string_lossy().to_string();
    let encoded = fake_project_path.replace(['/', '_'], "-");

    let claude_dir = tmp.join(".claude").join("projects").join(&encoded);
    fs::create_dir_all(&claude_dir).unwrap();

    let index = serde_json::json!({
        "project_path": fake_project_path
    });
    fs::write(
        claude_dir.join("sessions-index.json"),
        serde_json::to_string(&index).unwrap(),
    )
    .unwrap();

    // Transcript with only non-uuid entries (permission-mode / file-history-snapshot style).
    let session_id = "bbbbbbbb-bbbb-cccc-dddd-eeeeeeeeeeee";
    let lines = [
        serde_json::json!({ "type": "permission-mode", "mode": "default" }),
        serde_json::json!({ "type": "file-history-snapshot", "path": "/src/main.rs" }),
    ];
    let content = lines
        .iter()
        .map(|l| serde_json::to_string(l).unwrap())
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    fs::write(claude_dir.join(format!("{}.jsonl", session_id)), content).unwrap();

    let original_home = std::env::var("HOME").ok();
    unsafe { std::env::set_var("HOME", tmp.to_string_lossy().as_ref()) };

    let process = ProcessInfo {
        pid: 99992,
        parent_pid: None,
        cwd: fake_project_path.clone(),
        start_time: SystemTime::now() - Duration::from_secs(10),
    };

    let pane_map: HashMap<u32, String> = HashMap::new();
    let sessions = discover_sessions_with_processes(vec![process], &pane_map);

    if let Some(home) = original_home {
        unsafe { std::env::set_var("HOME", home) };
    }
    let _ = fs::remove_dir_all(&tmp);

    assert_eq!(sessions.len(), 1, "expected exactly one discovered session");

    let session = &sessions[0];
    assert_eq!(
        session.last_state_change_message_uuid, None,
        "last_state_change_message_uuid should be None when transcript has no uuid entries"
    );
    assert_eq!(
        session.prev_state_change_message_uuid, None,
        "prev_state_change_message_uuid should be None on initial discovery"
    );
}
