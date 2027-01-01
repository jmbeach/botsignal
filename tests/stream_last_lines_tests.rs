//! The transcript preview in the events of `GET /events`.

mod common;
mod event_stream_support;

use std::io::Write;

use botsignal::models::{Session, SessionAddRequest};
use event_stream_support::{API_KEY, EventStream, post, serve, state_with};
use tempfile::NamedTempFile;

/// A transcript of `messages` messages, each followed by a bookkeeping entry.
fn transcript(messages: usize) -> NamedTempFile {
    let mut file = NamedTempFile::new().unwrap();
    for i in 0..messages {
        let message = serde_json::json!({
            "type": "user",
            "index": i,
            "message": {"content": format!("message {i}")},
        });
        writeln!(file, "{message}").unwrap();
        writeln!(
            file,
            "{}",
            serde_json::json!({"type": "system", "index": i})
        )
        .unwrap();
    }
    file
}

fn session_with_transcript(id: &str, path: &std::path::Path) -> Session {
    Session {
        transcript_path: Some(path.to_str().unwrap().into()),
        ..common::session(id)
    }
}

/// The `index` of each message in a session's preview.
fn preview(session: &serde_json::Value) -> Vec<u64> {
    session["last_lines"]
        .as_array()
        .unwrap_or_else(|| panic!("last_lines should be an array: {session}"))
        .iter()
        .map(|line| line["index"].as_u64().unwrap())
        .collect()
}

// Pins the record's fields and its rules for absent values (REG-001 to
// REG-003), and what the transcript reader reports for a whole, a missing and
// an unreadable transcript (TRANS-001, TRANS-005, TRANS-019).
// @spec STREAM-016, TRANS-002
#[tokio::test]
async fn the_snapshot_lists_sessions_exactly_as_status_does() {
    let file = transcript(4);
    let directory = tempfile::tempdir().unwrap();
    let base = serve(state_with([
        session_with_transcript("whole", file.path()),
        session_with_transcript("missing", "/nonexistent/transcript.jsonl".as_ref()),
        session_with_transcript("unreadable", directory.path()),
        common::session("no-transcript"),
    ]))
    .await;

    let mut snapshot = EventStream::open(&base).await.snapshot().await;
    let mut status: serde_json::Value = reqwest::Client::new()
        .get(format!("{base}/status"))
        .bearer_auth(API_KEY)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    for list in [&mut snapshot, &mut status] {
        list["claudes"]
            .as_array_mut()
            .unwrap()
            .sort_by_key(|s| s["session_id"].as_str().unwrap().to_string());
    }
    assert_eq!(snapshot, status);

    let sessions = snapshot["claudes"].as_array().unwrap();
    for session in &sessions[..3] {
        assert!(session.get("last_lines").is_none(), "{session}");
        for anchor in [
            "last_state_change_message_uuid",
            "prev_state_change_message_uuid",
        ] {
            assert!(session[anchor].is_null() && session.get(anchor).is_some());
        }
    }
    assert_eq!(sessions[3]["session_id"], "whole");
    assert_eq!(preview(&sessions[3]), [0, 1, 2, 3]);
}

// The preview is read again for each event, so it holds what the transcript
// gained since the last one.
// @spec STREAM-018, STREAM-021, STREAM-022, TRANS-001
#[tokio::test]
async fn each_event_carries_the_preview_as_it_is_when_sent() {
    let mut file = transcript(6);
    let base = serve(state_with([])).await;
    let mut stream = EventStream::open(&base).await;
    stream.snapshot().await;

    let request = SessionAddRequest {
        transcript_path: Some(file.path().to_str().unwrap().into()),
        ..common::session_add_request("a")
    };
    post(&base, "/session-add", &request).await;
    let (name, data) = stream.next().await;
    assert_eq!(name, "session_added");
    assert_eq!(preview(&data["session"]), [1, 2, 3, 4, 5]);

    writeln!(
        file,
        "{}",
        serde_json::json!({"type": "user", "index": 6, "message": {"content": "more"}})
    )
    .unwrap();
    post(
        &base,
        "/pin",
        &serde_json::json!({"session_id": "a", "pinned": true}),
    )
    .await;
    let (name, data) = stream.next().await;
    assert_eq!(name, "session_updated");
    assert_eq!(preview(&data["session"]), [2, 3, 4, 5, 6]);
}
