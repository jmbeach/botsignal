// Session serialization tests for branch, tmux_session_name, tmux_window_name fields

use botsignal::models::Session;

// @spec REG-001
#[test]
fn session_with_all_context_fields_serializes_to_json() {
    let session = Session {
        session_id: "sess-ctx-1".into(),
        transcript_path: None,
        cwd: Some("/home/user/project".into()),
        permission_mode: None,
        tmux_pane: Some("%0".into()),
        terminal_app: None,
        current_state: None,
        last_lines: None,
        last_updated: None,
        branch: Some("feature/foo".into()),
        tmux_session_name: Some("dev".into()),
        tmux_window_name: Some("editor".into()),
        pinned: false,
        last_state_change_message_uuid: None,
        prev_state_change_message_uuid: None,
    };

    let json = serde_json::to_value(&session).unwrap();
    let obj = json.as_object().unwrap();

    assert_eq!(
        obj.get("branch").and_then(|v| v.as_str()),
        Some("feature/foo"),
        "branch should serialize correctly"
    );
    assert_eq!(
        obj.get("tmux_session_name").and_then(|v| v.as_str()),
        Some("dev"),
        "tmux_session_name should serialize correctly"
    );
    assert_eq!(
        obj.get("tmux_window_name").and_then(|v| v.as_str()),
        Some("editor"),
        "tmux_window_name should serialize correctly"
    );
}

// @spec REG-003
#[test]
fn session_with_context_fields_none_omits_from_json() {
    let session = Session {
        session_id: "sess-ctx-2".into(),
        transcript_path: None,
        cwd: None,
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
        last_state_change_message_uuid: None,
        prev_state_change_message_uuid: None,
    };

    let json = serde_json::to_value(&session).unwrap();
    let obj = json.as_object().unwrap();

    assert!(
        !obj.contains_key("branch"),
        "branch should be omitted from JSON when None"
    );
    assert!(
        !obj.contains_key("tmux_session_name"),
        "tmux_session_name should be omitted from JSON when None"
    );
    assert!(
        !obj.contains_key("tmux_window_name"),
        "tmux_window_name should be omitted from JSON when None"
    );
}

#[test]
fn deserializing_json_without_context_fields_defaults_to_none() {
    let json = serde_json::json!({
        "session_id": "sess-ctx-3",
    });

    let session: Session = serde_json::from_value(json).unwrap();

    assert_eq!(session.session_id, "sess-ctx-3");
    assert!(session.branch.is_none(), "branch should default to None");
    assert!(
        session.tmux_session_name.is_none(),
        "tmux_session_name should default to None"
    );
    assert!(
        session.tmux_window_name.is_none(),
        "tmux_window_name should default to None"
    );
}

// @spec REG-001,REG-003
#[test]
fn round_trip_preserves_context_field_values() {
    let session = Session {
        session_id: "sess-ctx-4".into(),
        transcript_path: None,
        cwd: None,
        permission_mode: None,
        tmux_pane: None,
        terminal_app: None,
        current_state: None,
        last_lines: None,
        last_updated: None,
        branch: Some("main".into()),
        tmux_session_name: Some("work".into()),
        tmux_window_name: Some("build".into()),
        pinned: false,
        last_state_change_message_uuid: None,
        prev_state_change_message_uuid: None,
    };

    let json_str = serde_json::to_string(&session).unwrap();
    let deserialized: Session = serde_json::from_str(&json_str).unwrap();

    assert_eq!(deserialized.branch.as_deref(), Some("main"));
    assert_eq!(deserialized.tmux_session_name.as_deref(), Some("work"));
    assert_eq!(deserialized.tmux_window_name.as_deref(), Some("build"));
}
