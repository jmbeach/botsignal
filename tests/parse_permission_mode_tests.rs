use botsignal::process_discovery::parse_permission_mode;
use std::fs;

// ---------------------------------------------------------------------------
// parse_permission_mode returns the last permissionMode
// value from user-type entries in a JSONL transcript
// ---------------------------------------------------------------------------

// @spec TRANS-009
#[test]
fn parse_permission_mode_returns_last_value() {
    let tmp = std::env::temp_dir().join(format!(
        "botsignal_test_ppm_last_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let jsonl_path = tmp.join("session.jsonl");
    let lines = vec![
        serde_json::json!({"type": "user", "permissionMode": "default"}),
        serde_json::json!({"type": "user", "permissionMode": "acceptEdits"}),
    ];
    let content: String = lines
        .iter()
        .map(|l| serde_json::to_string(l).unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&jsonl_path, content).unwrap();

    let result = parse_permission_mode(jsonl_path.to_str().unwrap());

    assert_eq!(
        result,
        Some("acceptEdits".to_string()),
        "should return the last permissionMode value from user entries"
    );

    let _ = fs::remove_dir_all(&tmp);
}

// ---------------------------------------------------------------------------
// parse_permission_mode returns None when no user-type
// entries exist in the transcript
// ---------------------------------------------------------------------------

// @spec TRANS-010
#[test]
fn parse_permission_mode_returns_none_for_no_user_entries() {
    let tmp = std::env::temp_dir().join(format!(
        "botsignal_test_ppm_nouser_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let jsonl_path = tmp.join("session.jsonl");
    let lines = vec![
        serde_json::json!({"type": "file-history-snapshot", "data": "something"}),
        serde_json::json!({"type": "assistant", "message": "hello"}),
    ];
    let content: String = lines
        .iter()
        .map(|l| serde_json::to_string(l).unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&jsonl_path, content).unwrap();

    let result = parse_permission_mode(jsonl_path.to_str().unwrap());

    assert_eq!(
        result, None,
        "should return None when there are no user-type entries"
    );

    let _ = fs::remove_dir_all(&tmp);
}

// ---------------------------------------------------------------------------
// parse_permission_mode returns None for a nonexistent file
// ---------------------------------------------------------------------------

// @spec TRANS-010
#[test]
fn parse_permission_mode_returns_none_for_missing_file() {
    let result = parse_permission_mode("/nonexistent/path.jsonl");

    assert_eq!(
        result, None,
        "should return None when the transcript file does not exist"
    );
}

// ---------------------------------------------------------------------------
// parse_permission_mode skips malformed lines and still
// extracts permissionMode from valid user entries
// ---------------------------------------------------------------------------

// @spec TRANS-011
#[test]
fn parse_permission_mode_skips_malformed_lines() {
    let tmp = std::env::temp_dir().join(format!(
        "botsignal_test_ppm_malformed_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let jsonl_path = tmp.join("session.jsonl");
    let valid_line = serde_json::json!({"type": "user", "permissionMode": "bypassPermissions"});
    let content = format!(
        "not valid json at all\n{}\n{{{{broken\n",
        serde_json::to_string(&valid_line).unwrap()
    );
    fs::write(&jsonl_path, content).unwrap();

    let result = parse_permission_mode(jsonl_path.to_str().unwrap());

    assert_eq!(
        result,
        Some("bypassPermissions".to_string()),
        "should skip malformed lines and return permissionMode from valid user entries"
    );

    let _ = fs::remove_dir_all(&tmp);
}
