//! What a state change does to the anchors when the transcript gives it no
//! uuid. Each test runs all three writers of state changes: `/notify`,
//! `/state-update` and the state poller.

mod common;

use std::path::Path;
use std::sync::{Arc, Mutex};

use axum::Json;
use axum::extract::State as Extract;
use axum::http::StatusCode;
use botsignal::models::{AppState, NotifyRequest, Session, State, StateUpdateRequest};
use botsignal::pane::{Classification, PaneReading};
use botsignal::state_poller::{claim_pane, poll_state_shared};

const ID: &str = "failed-read";
const PANE: &str = "%1";

#[derive(Debug, Clone, Copy)]
enum Writer {
    Notify,
    StateUpdate,
    Poller,
}

const WRITERS: [Writer; 3] = [Writer::Notify, Writer::StateUpdate, Writer::Poller];

/// An active session whose anchors are `prev` and `last`.
fn app_state(transcript: Option<&Path>, prev: Option<&str>, last: Option<&str>) -> AppState {
    let mut state = State::with_platform(botsignal::platform::NoopPlatform);
    let session = Session {
        transcript_path: transcript.map(|path| path.to_str().unwrap().to_string()),
        tmux_pane: Some(PANE.into()),
        current_state: Some("active".into()),
        prev_state_change_message_uuid: prev.map(str::to_string),
        last_state_change_message_uuid: last.map(str::to_string),
        ..common::session(ID)
    };
    state.sessions.insert(ID.into(), session);
    assert!(claim_pane(&mut state, PANE, ID, None));
    Arc::new(Mutex::new(state))
}

/// Moves the session from `active` to `idle`.
async fn go_idle(writer: Writer, state: &AppState) {
    match writer {
        Writer::Notify => {
            let request = NotifyRequest {
                session_id: ID.into(),
                message: "done".into(),
                title: "Claude".into(),
                notification_type: Some("stop".into()),
                tmux_pane: None,
            };
            let _ = botsignal::routes::notify(Extract(state.clone()), Json(request))
                .await
                .expect("a known session should be accepted");
        }
        Writer::StateUpdate => set_state(state, "idle").await,
        Writer::Poller => {
            state.lock().unwrap().pane_reader = Arc::new(|_pane: &str| {
                PaneReading::Readable(Classification {
                    state: Some("idle"),
                    permission_mode: None,
                    branch: None,
                })
            });
            poll_state_shared(state);
        }
    }
    let current = state.lock().unwrap().sessions[ID].current_state.clone();
    assert_eq!(current.as_deref(), Some("idle"), "{writer:?}");
}

async fn set_state(state: &AppState, to: &str) {
    let request = StateUpdateRequest {
        session_id: ID.into(),
        state: to.into(),
    };
    let status = botsignal::routes::state_update(Extract(state.clone()), Json(request)).await;
    assert_eq!(status, StatusCode::OK);
}

fn anchors(state: &AppState) -> (Option<String>, Option<String>) {
    let guard = state.lock().unwrap();
    let session = &guard.sessions[ID];
    (
        session.prev_state_change_message_uuid.clone(),
        session.last_state_change_message_uuid.clone(),
    )
}

fn pair(prev: Option<&str>, last: Option<&str>) -> (Option<String>, Option<String>) {
    (prev.map(str::to_string), last.map(str::to_string))
}

/// Pins that the anchor read tells "not completed" apart from "no uuid"
/// (`transcripts` § Return values).
// @spec SESS-050
#[tokio::test]
async fn a_read_that_does_not_complete_keeps_the_last_anchor() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("missing.jsonl");
    // A directory opens, but every read of it fails.
    for transcript in [missing.as_path(), dir.path()] {
        for writer in WRITERS {
            let state = app_state(Some(transcript), Some("u1"), Some("u2"));
            go_idle(writer, &state).await;
            assert_eq!(
                anchors(&state),
                pair(Some("u2"), Some("u2")),
                "{writer:?} with {transcript:?}"
            );
        }
    }
}

// @spec SESS-050
#[tokio::test]
async fn a_session_without_a_transcript_path_keeps_the_last_anchor() {
    for writer in WRITERS {
        let state = app_state(None, Some("u1"), Some("u2"));
        go_idle(writer, &state).await;
        assert_eq!(anchors(&state), pair(Some("u2"), Some("u2")), "{writer:?}");
    }
}

// @spec SESS-050
#[tokio::test]
async fn a_null_last_anchor_is_kept_too() {
    let dir = tempfile::tempdir().unwrap();
    for writer in WRITERS {
        let state = app_state(Some(dir.path()), Some("u1"), None);
        go_idle(writer, &state).await;
        assert_eq!(anchors(&state), pair(None, None), "{writer:?}");
    }
}

/// Pins the other side of the same distinction: a completed read that finds no
/// uuid replaces the anchor (`transcripts` § Return values).
// @spec SESS-001
#[tokio::test]
async fn a_completed_read_without_a_uuid_clears_the_last_anchor() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("transcript.jsonl");
    for content in ["", "{\"type\":\"system\"}\nnot json\n"] {
        std::fs::write(&path, content).unwrap();
        for writer in WRITERS {
            let state = app_state(Some(&path), Some("u1"), Some("u2"));
            go_idle(writer, &state).await;
            assert_eq!(
                anchors(&state),
                pair(Some("u2"), None),
                "{writer:?} with {content:?}"
            );
        }
    }
}

// @spec SESS-050, SESS-001
#[tokio::test]
async fn the_anchors_catch_up_once_reads_complete_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("transcript.jsonl");
    for writer in WRITERS {
        let _ = std::fs::remove_file(&path);
        let state = app_state(Some(&path), Some("u1"), Some("u2"));
        go_idle(writer, &state).await;

        std::fs::write(&path, "{\"uuid\":\"u4\"}\n").unwrap();
        set_state(&state, "active").await;
        assert_eq!(anchors(&state), pair(Some("u2"), Some("u4")), "{writer:?}");

        std::fs::write(&path, "{\"uuid\":\"u4\"}\n{\"uuid\":\"u5\"}\n").unwrap();
        set_state(&state, "idle").await;
        assert_eq!(anchors(&state), pair(Some("u4"), Some("u5")), "{writer:?}");
    }
}
