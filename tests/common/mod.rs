//! Shared builders for the records tests put in or send to the registry.
//!
//! Each builder fills every field except the id with its empty value. Tests
//! name only the fields they care about:
//!
//! ```ignore
//! Session { cwd: Some("/tmp".into()), ..common::session("sess-1") }
//! ```

// Each test file compiles this module separately and rarely uses all of it.
#![allow(dead_code)]

use botsignal::models::{Session, SessionAddRequest};

/// A session with the given id, not pinned, and every optional field `None`.
pub fn session(id: impl Into<String>) -> Session {
    Session {
        session_id: id.into(),
        transcript_path: None,
        cwd: None,
        pid: None,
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
    }
}

/// A `/session-add` body with the given id and every optional field `None`.
pub fn session_add_request(id: impl Into<String>) -> SessionAddRequest {
    SessionAddRequest {
        session_id: id.into(),
        transcript_path: None,
        cwd: None,
        permission_mode: None,
        tmux_pane: None,
        terminal_app: None,
        pid: None,
        source: None,
    }
}
