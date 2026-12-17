use botsignal::models::Session;

// ---------------------------------------------------------------------------
// Session struct has last_lines field with skip_serializing_if None
// ---------------------------------------------------------------------------

// @spec REG-003
#[test]
fn session_with_last_lines_none_omits_field_in_json() {
    let session = Session {
        session_id: "sess-1".into(),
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

    assert!(
        !json.as_object().unwrap().contains_key("last_lines"),
        "last_lines should be omitted from JSON when None"
    );
}

// @spec REG-003
#[test]
fn session_with_last_lines_some_includes_field_in_json() {
    let lines = vec![
        serde_json::json!({"type": "user", "message": "hello"}),
        serde_json::json!({"type": "assistant", "message": "hi"}),
    ];

    let session = Session {
        session_id: "sess-2".into(),
        transcript_path: None,
        cwd: None,
        permission_mode: None,
        tmux_pane: None,
        terminal_app: None,
        current_state: None,
        last_lines: Some(lines.clone()),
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
        obj.contains_key("last_lines"),
        "last_lines should be present in JSON when Some"
    );
    assert_eq!(
        obj.get("last_lines").unwrap(),
        &serde_json::json!([
            {"type": "user", "message": "hello"},
            {"type": "assistant", "message": "hi"},
        ]),
        "last_lines should serialize to the correct JSON array"
    );
}

#[test]
fn session_deserializes_without_last_lines_field() {
    let json = serde_json::json!({
        "session_id": "sess-3",
    });

    let session: Session = serde_json::from_value(json).unwrap();

    assert_eq!(session.session_id, "sess-3");
    assert!(
        session.last_lines.is_none(),
        "last_lines should default to None when missing from JSON"
    );
}

#[test]
fn session_deserializes_with_last_lines_field() {
    let json = serde_json::json!({
        "session_id": "sess-4",
        "last_lines": [
            {"type": "user", "message": "test"},
        ],
    });

    let session: Session = serde_json::from_value(json).unwrap();

    assert_eq!(session.session_id, "sess-4");
    let lines = session.last_lines.expect("last_lines should be Some");
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0], serde_json::json!({"type": "user", "message": "test"}));
}
