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

/// Runs `work` on its own thread and panics if it has not finished in 10
/// seconds, so a read that never ends fails its test instead of hanging it.
pub fn finishes<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || sender.send(work()));
    receiver
        .recv_timeout(std::time::Duration::from_secs(10))
        .expect("the work should finish")
}

/// What `GET /sessions/:session_id/messages-since-state-change` answers for a
/// session with this transcript path and `prev_state_change_message_uuid`.
pub fn activity_window(
    transcript_path: &std::path::Path,
    anchor: Option<&str>,
) -> botsignal::routes::MessagesSinceStateChangeResponse {
    use axum::extract::{Path, State};

    let session = Session {
        transcript_path: Some(transcript_path.to_str().unwrap().to_string()),
        prev_state_change_message_uuid: anchor.map(str::to_string),
        ..session("window")
    };
    let mut state = botsignal::models::State::with_platform(botsignal::platform::NoopPlatform);
    state.sessions.insert("window".to_string(), session);
    let state = std::sync::Arc::new(std::sync::Mutex::new(state));

    finishes(move || {
        tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(botsignal::routes::messages_since_state_change(
                State(state),
                Path("window".to_string()),
            ))
            .expect("a known session should give 200")
            .0
    })
}
