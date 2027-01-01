//! Falling behind, idling and ending. These drive the endpoint's response body
//! directly, so each test decides when the client reads.

mod common;
mod event_stream_support;

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::BodyDataStream;
use axum::extract::State;
use axum::response::IntoResponse;
use botsignal::event_stream::{end_streams_after, events};
use botsignal::models::{AppState, PinRequest, Session, StateEvent};
use event_stream_support::{parse_event, state_with};
use futures_util::StreamExt;

async fn open(state: &AppState) -> BodyDataStream {
    events(State(state.clone()))
        .await
        .into_response()
        .into_body()
        .into_data_stream()
}

async fn next_text(stream: &mut BodyDataStream) -> Option<String> {
    let chunk = stream.next().await?.unwrap();
    Some(String::from_utf8(chunk.to_vec()).unwrap())
}

async fn next(stream: &mut BodyDataStream) -> (String, serde_json::Value) {
    parse_event(&next_text(stream).await.expect("the stream should be open"))
}

/// Store `session` and announce it, as the registry does.
fn add(state: &AppState, session: Session) {
    let mut s = state.lock().unwrap();
    s.sessions
        .insert(session.session_id.clone(), session.clone());
    s.broadcast(StateEvent::SessionAdded { session });
}

fn listed(snapshot: &serde_json::Value) -> HashSet<String> {
    snapshot["claudes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["session_id"].as_str().unwrap().to_string())
        .collect()
}

// ---------------------------------------------------------------------------
// The snapshot and the events around it
// ---------------------------------------------------------------------------

// @spec STREAM-017
#[tokio::test(flavor = "multi_thread")]
async fn a_change_during_connection_is_in_the_snapshot_or_after_it_but_not_both() {
    // Fewer than the bus holds, so the client cannot fall behind.
    const SESSIONS: usize = 90;
    for _ in 0..50 {
        let state = state_with([]);
        let writer = std::thread::spawn({
            let state = state.clone();
            move || {
                for n in 0..SESSIONS {
                    add(&state, common::session(n.to_string()));
                }
            }
        });

        let mut stream = open(&state).await;
        let mut seen = listed(&next(&mut stream).await.1);
        while seen.len() < SESSIONS {
            let (name, data) = next(&mut stream).await;
            assert_eq!(name, "session_added");
            let id = data["session"]["session_id"].as_str().unwrap().to_string();
            assert!(seen.insert(id.clone()), "{id} was sent twice");
        }
        writer.join().unwrap();
    }
}

// @spec STREAM-023
#[tokio::test]
async fn a_client_that_fell_behind_is_sent_a_fresh_snapshot_and_no_backlog() {
    let state = state_with([]);
    let mut stream = open(&state).await;
    next(&mut stream).await;

    // Far more than the bus holds, none of it collected.
    for n in 0..500 {
        add(&state, common::session(n.to_string()));
    }

    let (name, data) = next(&mut stream).await;
    assert_eq!(name, "snapshot");
    assert_eq!(listed(&data).len(), 500);

    add(&state, common::session("after"));
    let (name, data) = next(&mut stream).await;
    assert_eq!(name, "session_added");
    assert_eq!(data["session"]["session_id"], "after");
}

#[derive(Clone, Default)]
struct LogCapture(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for LogCapture {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

// @spec STREAM-045
#[tokio::test]
async fn falling_behind_is_logged_with_how_many_events_were_missed() {
    let log = LogCapture::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);
    let state = state_with([]);
    let mut stream = open(&state).await;
    next(&mut stream).await;
    let held = {
        // A subscriber made now is asked to collect as many as the bus holds.
        let mut probe = state.lock().unwrap().broadcast_tx.subscribe();
        for n in 0..500 {
            add(&state, common::session(n.to_string()));
        }
        assert!(probe.try_recv().is_err());
        probe.len()
    };

    next(&mut stream).await;

    let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    let line = log.lines().find(|line| line.contains("fell behind"));
    let line = line.unwrap_or_else(|| panic!("no line about falling behind in: {log}"));
    assert!(line.contains(" INFO "), "{line}");
    assert!(line.ends_with(&format!("missed={}", 500 - held)), "{line}");
}

// ---------------------------------------------------------------------------
// Transcript reads
// ---------------------------------------------------------------------------

/// A transcript that cannot be read until `release` is called: opening a named
/// pipe waits for its other end.
#[cfg(unix)]
struct SlowTranscript {
    _dir: tempfile::TempDir,
    path: std::path::PathBuf,
}

#[cfg(unix)]
impl SlowTranscript {
    fn new() -> Self {
        use std::os::unix::ffi::OsStrExt;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("transcript.jsonl");
        let c_path = std::ffi::CString::new(path.as_os_str().as_bytes()).unwrap();
        // SAFETY: the path is a valid C string that outlives the call.
        assert_eq!(unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) }, 0);
        Self { _dir: dir, path }
    }

    fn session(&self, id: &str) -> Session {
        Session {
            transcript_path: Some(self.path.to_str().unwrap().into()),
            ..common::session(id)
        }
    }

    async fn release(&self) {
        let path = self.path.clone();
        tokio::task::spawn_blocking(move || {
            std::fs::OpenOptions::new().write(true).open(path).unwrap()
        })
        .await
        .unwrap();
    }
}

// This runtime has one async worker, so a read on it, or one holding the lock,
// would leave the request below waiting forever.
// @spec STREAM-022, STREAM-043
#[cfg(unix)]
#[tokio::test]
async fn a_slow_transcript_holds_up_its_own_stream_only() {
    let slow = SlowTranscript::new();
    let state = state_with([]);
    let mut stream = open(&state).await;
    next(&mut stream).await;
    add(&state, slow.session("slow"));
    add(&state, common::session("quick"));

    let reader = tokio::spawn(async move {
        let first = next(&mut stream).await.1;
        let second = next(&mut stream).await.1;
        [first, second].map(|data| data["session"]["session_id"].clone())
    });
    tokio::time::sleep(Duration::from_millis(50)).await;

    let pin = PinRequest {
        session_id: "quick".into(),
        pinned: true,
    };
    let answer = botsignal::routes::pin(State(state.clone()), axum::Json(pin)).await;
    assert_eq!(answer, 200);
    assert!(!reader.is_finished(), "the slow event should still be read");

    slow.release().await;
    assert_eq!(reader.await.unwrap(), ["slow", "quick"]);
}

// ---------------------------------------------------------------------------
// Idling
// ---------------------------------------------------------------------------

// @spec STREAM-037
#[tokio::test(start_paused = true)]
async fn an_idle_stream_carries_a_comment_every_15_seconds() {
    let state = state_with([]);
    let mut stream = open(&state).await;
    next(&mut stream).await;

    for _ in 0..2 {
        let quiet_since = tokio::time::Instant::now();
        let text = next_text(&mut stream).await.unwrap();
        assert!(text.starts_with(':'), "expected a comment, got {text:?}");
        let quiet_for = quiet_since.elapsed();
        assert!(
            (Duration::from_secs(15)..Duration::from_millis(15_100)).contains(&quiet_for),
            "{quiet_for:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Ending
// ---------------------------------------------------------------------------

// @spec STREAM-038, STREAM-040
#[tokio::test]
async fn an_open_stream_ends_without_its_backlog() {
    let state = state_with([]);
    let mut streams = [open(&state).await, open(&state).await];
    for stream in &mut streams {
        next(stream).await;
    }
    add(&state, common::session("uncollected"));

    end_streams_after(state.clone(), async {}).await;

    for stream in &mut streams {
        assert_eq!(next_text(stream).await, None);
    }
}

// @spec STREAM-038
#[tokio::test]
async fn a_stream_waiting_for_an_event_ends() {
    let state = state_with([]);
    let mut stream = open(&state).await;
    next(&mut stream).await;
    let waiting = tokio::spawn(async move { next_text(&mut stream).await });
    tokio::task::yield_now().await;

    end_streams_after(state.clone(), async {}).await;

    assert_eq!(waiting.await.unwrap(), None);
}

// @spec STREAM-039
#[tokio::test]
async fn a_stream_with_its_snapshot_unsent_sends_it_and_ends() {
    let state = state_with([common::session("a")]);
    let mut opened_before = open(&state).await;
    end_streams_after(state.clone(), async {}).await;
    let mut opened_after = open(&state).await;

    for stream in [&mut opened_before, &mut opened_after] {
        let (name, data) = next(stream).await;
        assert_eq!(name, "snapshot");
        assert_eq!(listed(&data), HashSet::from(["a".to_string()]));
        assert_eq!(next_text(stream).await, None);
    }
}

// @spec STREAM-040
#[tokio::test]
async fn streams_stay_open_until_the_future_completes() {
    let state = state_with([]);
    let mut stream = open(&state).await;
    next(&mut stream).await;
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let ending = tokio::spawn(end_streams_after(state.clone(), async {
        stopped.await.unwrap();
    }));
    tokio::task::yield_now().await;

    add(&state, common::session("a"));
    assert_eq!(next(&mut stream).await.0, "session_added");
    assert!(!ending.is_finished());

    stop.send(()).unwrap();
    ending.await.unwrap();
    assert_eq!(next_text(&mut stream).await, None);
}
