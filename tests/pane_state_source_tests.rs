//! Session state from the pane: which source decides a session's state each
//! poll, the hook grace window, pane ownership, permission mode from the
//! pane, and the poller's timing. The pane reading itself is faked through
//! `State::pane_reader`, so these tests drive session-state's rules, not the
//! pane classifier.

mod common;

use std::collections::HashMap;
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use botsignal::models::{AppState, PaneReader, Session, State, StateEvent, StatusResponse};
use botsignal::pane::{BranchPattern, Classification, PaneReading, UnreadableReason};
use botsignal::state_poller::{
    self, HOOK_GRACE, POLL_INTERVAL, poll_state_shared, register_discovered,
};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Pane readings the fake reader hands out, keyed by pane id. A pane not in
/// the map reads as unreadable.
#[derive(Clone, Default)]
struct Readings(Arc<Mutex<HashMap<String, PaneReading>>>, Arc<AtomicUsize>);

impl Readings {
    fn set(&self, pane: &str, reading: PaneReading) {
        self.0.lock().unwrap().insert(pane.to_string(), reading);
    }
    fn calls(&self) -> usize {
        self.1.load(Ordering::SeqCst)
    }
    fn reader(&self) -> PaneReader {
        let map = self.0.clone();
        let calls = self.1.clone();
        Arc::new(move |pane: &str| {
            calls.fetch_add(1, Ordering::SeqCst);
            map.lock()
                .unwrap()
                .get(pane)
                .cloned()
                .unwrap_or(PaneReading::Unreadable(UnreadableReason::CaptureFailed))
        })
    }
}

fn fixture(name: &str) -> String {
    let path = format!(
        "{}/tests/fixtures/pane/{}.txt",
        env!("CARGO_MANIFEST_DIR"),
        name
    );
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("reading {path}: {e}"))
}

/// A reading of a fixture capture.
fn read_fixture(name: &str) -> PaneReading {
    PaneReading::Readable(botsignal::pane::classify(
        &fixture(name),
        &BranchPattern::default(),
    ))
}

fn readable(state: &'static str, mode: Option<&'static str>) -> PaneReading {
    PaneReading::Readable(Classification {
        state: Some(state),
        permission_mode: mode,
        branch: None,
    })
}

/// A readable screen that matches no classification rule (PANE-018).
fn unrecognised(mode: Option<&'static str>) -> PaneReading {
    PaneReading::Readable(Classification {
        state: None,
        permission_mode: mode,
        branch: None,
    })
}

/// Poll as many times as it takes an unreadable pane to fall back (SESS-024).
fn poll_until_fallback(state: &AppState) {
    for _ in 0..3 {
        poll_state_shared(state);
    }
}

/// Treat exactly the given pids as running processes (SESS-028).
fn running(state: &AppState, pids: &[u32]) {
    let pids = pids.to_vec();
    state.lock().unwrap().process_alive = Arc::new(move |pid| pids.contains(&pid));
}

/// A transcript whose last entry infers `idle` (an assistant turn that ended).
fn idle_transcript(dir: &tempfile::TempDir, name: &str) -> String {
    let path = dir.path().join(name);
    let line =
        r#"{"type":"assistant","uuid":"u-idle","message":{"stop_reason":"end_turn","content":[]}}"#;
    std::fs::write(&path, format!("{line}\n")).unwrap();
    path.to_string_lossy().into_owned()
}

fn session(id: &str, pane: Option<&str>, transcript: Option<&str>, current: &str) -> Session {
    Session {
        tmux_pane: pane.map(str::to_string),
        transcript_path: transcript.map(str::to_string),
        current_state: Some(current.to_string()),
        ..common::session(id)
    }
}

fn app_state(readings: &Readings, sessions: Vec<Session>) -> AppState {
    let mut state = State::with_platform(botsignal::platform::NoopPlatform);
    state.pane_reader = readings.reader();
    for s in sessions {
        state.sessions.insert(s.session_id.clone(), s);
    }
    Arc::new(Mutex::new(state))
}

fn own(state: &AppState, pane: &str, session_id: &str) {
    state
        .lock()
        .unwrap()
        .tracking
        .pane_owners
        .insert(pane.to_string(), session_id.to_string());
}

fn current(state: &AppState, id: &str) -> Option<String> {
    state
        .lock()
        .unwrap()
        .sessions
        .get(id)
        .and_then(|s| s.current_state.clone())
}

fn mode(state: &AppState, id: &str) -> Option<String> {
    state
        .lock()
        .unwrap()
        .sessions
        .get(id)
        .and_then(|s| s.permission_mode.clone())
}

/// Mark a hook-driven request for `id` as handled `ago` before now.
fn hook_handled(state: &AppState, id: &str, ago: Duration) {
    let at = Instant::now()
        .checked_sub(ago)
        .expect("clock far enough from boot");
    state
        .lock()
        .unwrap()
        .tracking
        .last_hook_at
        .insert(id.to_string(), at);
}

async fn start_server(state: AppState) -> String {
    let app = botsignal::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

struct LogCapture(Arc<Mutex<Vec<u8>>>);
impl Write for LogCapture {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Run `f` and return the log lines it emitted at info level or above.
fn logs_of(f: impl FnOnce()) -> Vec<String> {
    let buffer = Arc::new(Mutex::new(Vec::new()));
    let writer = buffer.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || LogCapture(writer.clone()))
        .with_max_level(tracing::Level::INFO)
        .with_ansi(false)
        .finish();
    tracing::subscriber::with_default(subscriber, f);
    let bytes = buffer.lock().unwrap();
    String::from_utf8_lossy(&bytes)
        .lines()
        .map(str::to_string)
        .collect()
}

fn count_matching(lines: &[String], needles: &[&str]) -> usize {
    lines
        .iter()
        .filter(|l| needles.iter().all(|n| l.contains(n)))
        .count()
}

// ---------------------------------------------------------------------------
// Choosing the source
// ---------------------------------------------------------------------------

// @spec SESS-023
#[test]
fn an_owned_readable_pane_decides_the_state_over_the_transcript() {
    let dir = tempfile::tempdir().unwrap();
    let t = idle_transcript(&dir, "a.jsonl");
    let readings = Readings::default();
    readings.set("%1", readable("waiting_for_permission", None));
    let state = app_state(&readings, vec![session("a", Some("%1"), Some(&t), "idle")]);
    own(&state, "%1", "a");

    poll_state_shared(&state);

    assert_eq!(
        current(&state, "a").as_deref(),
        Some("waiting_for_permission")
    );
}

// @spec SESS-024
#[test]
fn a_session_on_a_pane_it_does_not_own_takes_its_transcript() {
    let dir = tempfile::tempdir().unwrap();
    let t = idle_transcript(&dir, "b.jsonl");
    let readings = Readings::default();
    readings.set("%1", readable("active", None));
    let state = app_state(
        &readings,
        vec![
            session("a", Some("%1"), None, "idle"),
            session("b", Some("%1"), Some(&t), "active"),
        ],
    );
    own(&state, "%1", "a");

    poll_state_shared(&state);

    assert_eq!(
        current(&state, "a").as_deref(),
        Some("active"),
        "the owner reads the pane"
    );
    assert_eq!(
        current(&state, "b").as_deref(),
        Some("idle"),
        "the other session reads its transcript"
    );
}

// @spec SESS-024
#[test]
fn an_unreadable_pane_falls_back_to_the_transcript() {
    let dir = tempfile::tempdir().unwrap();
    let t = idle_transcript(&dir, "a.jsonl");
    let readings = Readings::default(); // %1 unset: unreadable
    let state = app_state(
        &readings,
        vec![session("a", Some("%1"), Some(&t), "active")],
    );
    own(&state, "%1", "a");

    poll_until_fallback(&state);

    assert_eq!(current(&state, "a").as_deref(), Some("idle"));
}

// @spec SESS-036
#[test]
fn an_unreadable_pane_holds_the_state_for_two_polls() {
    let dir = tempfile::tempdir().unwrap();
    let t = idle_transcript(&dir, "a.jsonl");
    let readings = Readings::default(); // %1 unset: unreadable
    let state = app_state(
        &readings,
        vec![session("a", Some("%1"), Some(&t), "active")],
    );
    own(&state, "%1", "a");

    poll_state_shared(&state);
    poll_state_shared(&state);
    assert_eq!(
        current(&state, "a").as_deref(),
        Some("active"),
        "two unreadable readings keep the state"
    );

    poll_state_shared(&state);
    assert_eq!(
        current(&state, "a").as_deref(),
        Some("idle"),
        "the third falls back"
    );
}

// @spec SESS-036
#[test]
fn a_readable_poll_restarts_the_unreadable_count() {
    let dir = tempfile::tempdir().unwrap();
    let t = idle_transcript(&dir, "a.jsonl");
    let readings = Readings::default();
    let state = app_state(
        &readings,
        vec![session("a", Some("%1"), Some(&t), "active")],
    );
    own(&state, "%1", "a");

    poll_state_shared(&state); // unreadable 1
    poll_state_shared(&state); // unreadable 2
    readings.set("%1", readable("active", None));
    poll_state_shared(&state); // readable: count restarts
    readings.0.lock().unwrap().clear();
    poll_state_shared(&state); // unreadable 1
    poll_state_shared(&state); // unreadable 2

    assert_eq!(current(&state, "a").as_deref(), Some("active"));
}

// @spec SESS-037
#[test]
fn an_unrecognised_screen_keeps_the_state_and_stays_on_the_pane() {
    let dir = tempfile::tempdir().unwrap();
    let t = idle_transcript(&dir, "a.jsonl");
    let readings = Readings::default();
    readings.set("%1", unrecognised(Some("plan")));
    let state = app_state(
        &readings,
        vec![session("a", Some("%1"), Some(&t), "active")],
    );
    own(&state, "%1", "a");

    for _ in 0..4 {
        poll_state_shared(&state);
    }

    assert_eq!(
        current(&state, "a").as_deref(),
        Some("active"),
        "neither idle nor the transcript's state"
    );
    assert_eq!(
        mode(&state, "a").as_deref(),
        Some("plan"),
        "the mode still applies (SESS-031)"
    );
}

// @spec SESS-037
#[test]
fn an_unrecognised_screen_is_logged_once_until_a_state_is_read() {
    let readings = Readings::default();
    readings.set("%1", unrecognised(None));
    let state = app_state(&readings, vec![session("unk", Some("%1"), None, "idle")]);
    own(&state, "%1", "unk");

    let lines = logs_of(|| {
        poll_state_shared(&state);
        poll_state_shared(&state);
        readings.set("%1", readable("idle", None));
        poll_state_shared(&state);
        readings.set("%1", unrecognised(None));
        poll_state_shared(&state);
    });

    assert_eq!(
        count_matching(&lines, &["unk", "unrecognised"]),
        2,
        "{lines:#?}"
    );
    assert_eq!(
        count_matching(&lines, &["unk", "state source"]),
        0,
        "an unrecognised screen is not a switch to the transcript: {lines:#?}"
    );
}

// @spec REG-025
#[test]
fn a_pane_driven_change_writes_the_current_time_to_last_updated() {
    let dir = tempfile::tempdir().unwrap();
    let t = idle_transcript(&dir, "a.jsonl");
    // An old transcript: its mtime is well before now.
    let old = std::time::SystemTime::now() - Duration::from_secs(3600);
    std::fs::File::options()
        .write(true)
        .open(&t)
        .unwrap()
        .set_modified(old)
        .unwrap();
    let readings = Readings::default();
    readings.set("%1", readable("active", None));
    let state = app_state(&readings, vec![session("a", Some("%1"), Some(&t), "idle")]);
    own(&state, "%1", "a");

    let before = chrono::Utc::now();
    poll_state_shared(&state);

    let last = state.lock().unwrap().sessions["a"]
        .last_updated
        .clone()
        .unwrap();
    let last = chrono::DateTime::parse_from_rfc3339(&last).unwrap();
    assert!(
        last >= before - chrono::Duration::seconds(1),
        "last_updated {last} is the transcript's mtime, not the current time"
    );
}

// @spec SESS-024
#[test]
fn a_session_without_a_pane_takes_its_transcript() {
    let dir = tempfile::tempdir().unwrap();
    let t = idle_transcript(&dir, "a.jsonl");
    let readings = Readings::default();
    let state = app_state(&readings, vec![session("a", None, Some(&t), "active")]);

    poll_state_shared(&state);

    assert_eq!(current(&state, "a").as_deref(), Some("idle"));
    assert_eq!(readings.calls(), 0, "no pane, no reading");
}

// @spec SESS-034
#[test]
fn a_fallback_session_without_a_transcript_keeps_its_state() {
    let readings = Readings::default(); // unreadable
    let state = app_state(&readings, vec![session("a", Some("%1"), None, "idle")]);
    own(&state, "%1", "a");

    poll_until_fallback(&state);

    assert_eq!(
        current(&state, "a").as_deref(),
        Some("idle"),
        "not forced to active"
    );
}

// @spec SESS-019
#[test]
fn the_first_fallback_poll_after_the_pane_infers_even_when_the_transcript_is_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let t = idle_transcript(&dir, "a.jsonl");
    let readings = Readings::default();
    readings.set("%1", readable("active", None));
    let state = app_state(&readings, vec![session("a", Some("%1"), Some(&t), "idle")]);
    own(&state, "%1", "a");

    // The pane says active; the poller writes the current time as
    // last_updated, so the transcript is now "unchanged".
    poll_state_shared(&state);
    assert_eq!(current(&state, "a").as_deref(), Some("active"));

    // The pane becomes unreadable: the first fallback poll infers anyway.
    readings.0.lock().unwrap().clear();
    poll_until_fallback(&state);
    assert_eq!(current(&state, "a").as_deref(), Some("idle"));

    // Later fallback polls skip an unchanged transcript as before.
    state
        .lock()
        .unwrap()
        .sessions
        .get_mut("a")
        .unwrap()
        .current_state = Some("active".into());
    poll_state_shared(&state);
    assert_eq!(current(&state, "a").as_deref(), Some("active"));
}

// @spec SESS-001, SESS-023
#[test]
fn a_pane_driven_change_shifts_the_anchors() {
    let dir = tempfile::tempdir().unwrap();
    let t = idle_transcript(&dir, "a.jsonl");
    let readings = Readings::default();
    readings.set("%1", readable("active", None));
    let mut s = session("a", Some("%1"), Some(&t), "idle");
    s.last_state_change_message_uuid = Some("u-before".into());
    let state = app_state(&readings, vec![s]);
    own(&state, "%1", "a");

    poll_state_shared(&state);

    let guard = state.lock().unwrap();
    let s = guard.sessions.get("a").unwrap();
    assert_eq!(
        s.prev_state_change_message_uuid.as_deref(),
        Some("u-before")
    );
    assert_eq!(s.last_state_change_message_uuid.as_deref(), Some("u-idle"));
}

// ---------------------------------------------------------------------------
// The hook grace window
// ---------------------------------------------------------------------------

// @spec SESS-025
#[test]
fn inside_the_grace_window_the_pane_does_not_overrule_a_hook() {
    let readings = Readings::default();
    readings.set("%1", readable("active", None));
    let state = app_state(&readings, vec![session("a", Some("%1"), None, "idle")]);
    own(&state, "%1", "a");

    hook_handled(&state, "a", Duration::from_millis(100));
    poll_state_shared(&state);
    assert_eq!(current(&state, "a").as_deref(), Some("idle"));

    hook_handled(&state, "a", HOOK_GRACE + Duration::from_millis(500));
    poll_state_shared(&state);
    assert_eq!(
        current(&state, "a").as_deref(),
        Some("active"),
        "after the window the pane wins"
    );
}

// @spec SESS-025
#[test]
fn inside_the_grace_window_transcript_inference_does_not_apply_either() {
    let dir = tempfile::tempdir().unwrap();
    let t = idle_transcript(&dir, "a.jsonl");
    let readings = Readings::default();
    let state = app_state(&readings, vec![session("a", None, Some(&t), "active")]);

    hook_handled(&state, "a", Duration::from_millis(100));
    poll_state_shared(&state);

    assert_eq!(current(&state, "a").as_deref(), Some("active"));
}

// @spec SESS-025
#[test]
fn a_hook_handled_while_the_poller_reads_the_pane_still_holds_the_state() {
    let readings = Readings::default();
    let state = app_state(&readings, vec![session("a", Some("%1"), None, "idle")]);
    own(&state, "%1", "a");
    // The hook lands after the poller's snapshot, while the capture runs.
    let during = state.clone();
    state.lock().unwrap().pane_reader = Arc::new(move |_pane: &str| {
        during
            .lock()
            .unwrap()
            .tracking
            .last_hook_at
            .insert("a".into(), Instant::now());
        readable("active", None)
    });

    poll_state_shared(&state);

    assert_eq!(current(&state, "a").as_deref(), Some("idle"));
}

// @spec SESS-023
#[test]
fn a_reading_is_dropped_when_another_session_claims_the_pane_mid_cycle() {
    let readings = Readings::default();
    let mut old = session("old", Some("%1"), None, "idle");
    old.permission_mode = Some("auto".into());
    let state = app_state(&readings, vec![old]);
    own(&state, "%1", "old");
    // A `/resume` registers a new session on the pane while the capture runs.
    let during = state.clone();
    state.lock().unwrap().pane_reader = Arc::new(move |_pane: &str| {
        during.lock().unwrap().tracking.claim_pane("%1", "new");
        readable("active", Some("plan"))
    });

    poll_state_shared(&state);

    assert_eq!(current(&state, "old").as_deref(), Some("idle"));
    assert_eq!(mode(&state, "old").as_deref(), Some("auto"));
}

// @spec SESS-023
#[test]
fn a_reading_is_dropped_when_the_session_moves_to_another_pane_mid_cycle() {
    let readings = Readings::default();
    let state = app_state(&readings, vec![session("a", Some("%1"), None, "idle")]);
    own(&state, "%1", "a");
    let during = state.clone();
    state.lock().unwrap().pane_reader = Arc::new(move |_pane: &str| {
        let mut s = during.lock().unwrap();
        s.sessions.get_mut("a").unwrap().tmux_pane = Some("%2".into());
        readable("active", None)
    });

    poll_state_shared(&state);

    assert_eq!(current(&state, "a").as_deref(), Some("idle"));
}

// @spec SESS-038
#[test]
fn a_reading_is_dropped_when_the_session_re_registers_mid_cycle() {
    let readings = Readings::default();
    let state = app_state(&readings, vec![session("a", Some("%1"), None, "idle")]);
    own(&state, "%1", "a");
    // `/session-add` for the same session on the same pane lands while the
    // capture runs: a fresh record, still owning the pane.
    let during = state.clone();
    state.lock().unwrap().pane_reader = Arc::new(move |_pane: &str| {
        let mut guard = during.lock().unwrap();
        let mut fresh = session("a", Some("%1"), None, "waiting_for_user");
        fresh.permission_mode = Some("auto".into());
        guard.sessions.insert("a".into(), fresh);
        guard.tracking.record_write("a");
        readable("active", Some("plan"))
    });

    poll_state_shared(&state);

    assert_eq!(
        current(&state, "a").as_deref(),
        Some("waiting_for_user"),
        "the reading predates the fresh record"
    );
    assert_eq!(mode(&state, "a").as_deref(), Some("auto"));
}

// @spec SESS-038
#[test]
fn a_transcript_update_is_dropped_when_a_request_wrote_the_session_mid_cycle() {
    let dir = tempfile::tempdir().unwrap();
    let t = idle_transcript(&dir, "a.jsonl");
    let readings = Readings::default();
    let state = app_state(&readings, vec![session("a", None, Some(&t), "active")]);
    // Another session's pane read gives the test a hook into mid-cycle.
    let mut other = session("b", Some("%2"), None, "idle");
    other.transcript_path = None;
    state.lock().unwrap().sessions.insert("b".into(), other);
    own(&state, "%2", "b");
    let during = state.clone();
    state.lock().unwrap().pane_reader = Arc::new(move |_pane: &str| {
        during.lock().unwrap().tracking.record_write("a");
        readable("idle", None)
    });

    poll_state_shared(&state);

    assert_eq!(current(&state, "a").as_deref(), Some("active"));
}

// @spec SESS-038
#[tokio::test(flavor = "multi_thread")]
async fn accepted_requests_record_a_write() {
    let state = app_state(&Readings::default(), vec![]);
    let base = start_server(state.clone()).await;
    let client = reqwest::Client::new();
    let written = |state: &AppState| state.lock().unwrap().tracking.last_write.get("w").copied();

    client
        .post(format!("{base}/session-add"))
        .json(&common::session_add_request("w"))
        .send()
        .await
        .unwrap();
    let after_add = written(&state).expect("session-add records a write");

    tokio::time::sleep(Duration::from_millis(5)).await;
    let resp = client
        .post(format!("{base}/state-update"))
        .json(&serde_json::json!({"session_id": "w", "state": "idle"}))
        .send()
        .await
        .unwrap();
    assert!(resp.status().is_success(), "{}", resp.status());
    assert!(
        written(&state).unwrap() > after_add,
        "state-update records a write"
    );
}

// @spec SESS-025
#[test]
fn the_grace_window_is_three_seconds() {
    assert_eq!(HOOK_GRACE, Duration::from_secs(3));
}

// @spec SESS-025
#[tokio::test(flavor = "multi_thread")]
async fn a_handled_hook_request_starts_the_window_even_when_it_repeats_the_state() {
    let readings = Readings::default();
    readings.set("%1", readable("active", None));
    let state = app_state(&readings, vec![session("a", Some("%1"), None, "idle")]);
    own(&state, "%1", "a");
    let base = start_server(state.clone()).await;

    // `stop` sets idle, which the session already is.
    let resp = reqwest::Client::new()
        .post(format!("{base}/notify"))
        .json(&serde_json::json!({"session_id": "a", "title": "t", "message": "m", "notification_type": "stop"}))
        .send()
        .await
        .unwrap();
    assert!(resp.status().is_success());

    poll_state_shared(&state);
    assert_eq!(current(&state, "a").as_deref(), Some("idle"));
}

// @spec SESS-025
#[tokio::test(flavor = "multi_thread")]
async fn a_state_update_starts_the_window() {
    let readings = Readings::default();
    readings.set("%1", readable("idle", None));
    let state = app_state(&readings, vec![session("a", Some("%1"), None, "idle")]);
    own(&state, "%1", "a");
    let base = start_server(state.clone()).await;

    let resp = reqwest::Client::new()
        .post(format!("{base}/state-update"))
        .json(&serde_json::json!({"session_id": "a", "state": "active"}))
        .send()
        .await
        .unwrap();
    assert!(resp.status().is_success());

    poll_state_shared(&state);
    assert_eq!(current(&state, "a").as_deref(), Some("active"));
}

// @spec SESS-025, SESS-009
#[tokio::test(flavor = "multi_thread")]
async fn a_rejected_state_update_does_not_start_the_window() {
    let readings = Readings::default();
    readings.set("%1", readable("active", None));
    let state = app_state(&readings, vec![session("a", Some("%1"), None, "idle")]);
    own(&state, "%1", "a");
    let base = start_server(state.clone()).await;

    let resp = reqwest::Client::new()
        .post(format!("{base}/state-update"))
        .json(&serde_json::json!({"session_id": "a", "state": "not-a-state"}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status().as_u16(), 400);

    poll_state_shared(&state);
    assert_eq!(current(&state, "a").as_deref(), Some("active"));
}

// ---------------------------------------------------------------------------
// Permission mode from the pane
// ---------------------------------------------------------------------------

// @spec SESS-031
#[test]
fn the_pane_keeps_permission_mode_current_without_touching_last_updated() {
    let readings = Readings::default();
    readings.set("%1", readable("idle", Some("plan")));
    let mut s = session("a", Some("%1"), None, "idle");
    s.permission_mode = Some("auto".into());
    s.last_updated = Some("2026-01-01T00:00:00+00:00".into());
    let state = app_state(&readings, vec![s]);
    own(&state, "%1", "a");

    poll_state_shared(&state);

    assert_eq!(mode(&state, "a").as_deref(), Some("plan"));
    let guard = state.lock().unwrap();
    assert_eq!(
        guard.sessions["a"].last_updated.as_deref(),
        Some("2026-01-01T00:00:00+00:00")
    );
}

// @spec SESS-031
#[test]
fn the_pane_updates_permission_mode_during_the_grace_window() {
    let readings = Readings::default();
    readings.set("%1", readable("active", Some("acceptEdits")));
    let mut s = session("a", Some("%1"), None, "idle");
    s.permission_mode = Some("default".into());
    let state = app_state(&readings, vec![s]);
    own(&state, "%1", "a");
    hook_handled(&state, "a", Duration::from_millis(100));

    poll_state_shared(&state);

    assert_eq!(
        current(&state, "a").as_deref(),
        Some("idle"),
        "state held by the window"
    );
    assert_eq!(
        mode(&state, "a").as_deref(),
        Some("acceptEdits"),
        "mode is not"
    );
}

// @spec SESS-031
#[test]
fn a_pane_the_session_does_not_own_does_not_set_its_mode() {
    let readings = Readings::default();
    readings.set("%1", readable("idle", Some("plan")));
    let mut b = session("b", Some("%1"), None, "idle");
    b.permission_mode = Some("auto".into());
    let state = app_state(&readings, vec![session("a", Some("%1"), None, "idle"), b]);
    own(&state, "%1", "a");

    poll_state_shared(&state);

    assert_eq!(mode(&state, "b").as_deref(), Some("auto"));
}

// @spec SESS-035
#[test]
fn a_reading_with_no_mode_leaves_the_mode_alone() {
    let readings = Readings::default();
    readings.set("%1", readable("waiting_for_permission", None));
    let mut s = session("a", Some("%1"), None, "idle");
    s.permission_mode = Some("auto".into());
    let state = app_state(&readings, vec![s]);
    own(&state, "%1", "a");

    poll_state_shared(&state);

    assert_eq!(mode(&state, "a").as_deref(), Some("auto"));
}

// @spec STREAM-009
#[test]
fn one_session_updated_per_session_per_cycle() {
    let readings = Readings::default();
    readings.set("%1", readable("idle", Some("plan"))); // mode only
    readings.set("%2", readable("active", Some("plan"))); // state and mode
    let mut a = session("a", Some("%1"), None, "idle");
    a.permission_mode = Some("auto".into());
    let mut b = session("b", Some("%2"), None, "idle");
    b.permission_mode = Some("auto".into());
    let state = app_state(&readings, vec![a, b]);
    own(&state, "%1", "a");
    own(&state, "%2", "b");
    let mut rx = state.lock().unwrap().broadcast_tx.subscribe();

    poll_state_shared(&state);

    let mut per_session: HashMap<String, usize> = HashMap::new();
    while let Ok(event) = rx.try_recv() {
        if let StateEvent::SessionUpdated { session } = event {
            *per_session.entry(session.session_id).or_default() += 1;
        }
    }
    assert_eq!(per_session.get("a"), Some(&1), "mode-only change");
    assert_eq!(
        per_session.get("b"),
        Some(&1),
        "state and mode change together"
    );
}

// ---------------------------------------------------------------------------
// Git branch from the pane
// ---------------------------------------------------------------------------

/// A readable screen in `state` whose status line shows `branch`.
fn on_branch(state: Option<&'static str>, branch: Option<&str>) -> PaneReading {
    PaneReading::Readable(Classification {
        state,
        permission_mode: None,
        branch: branch.map(str::to_string),
    })
}

/// An idle session in `%1` whose record has `branch`.
fn session_on_branch(id: &str, branch: Option<&str>) -> Session {
    Session {
        branch: branch.map(str::to_string),
        last_updated: Some("2026-01-01T00:00:00+00:00".into()),
        ..session(id, Some("%1"), None, "idle")
    }
}

fn branch(state: &AppState, id: &str) -> Option<String> {
    state.lock().unwrap().sessions[id].branch.clone()
}

// @spec SESS-051, STREAM-009
#[test]
fn a_branch_switch_reaches_clients_in_one_update_without_touching_last_updated() {
    for before in [Some("orange"), None] {
        let readings = Readings::default();
        readings.set("%1", on_branch(Some("idle"), Some("bts-x5m")));
        let state = app_state(&readings, vec![session_on_branch("a", before)]);
        own(&state, "%1", "a");
        let mut rx = state.lock().unwrap().broadcast_tx.subscribe();

        poll_state_shared(&state);
        poll_state_shared(&state);

        match rx.try_recv() {
            Ok(StateEvent::SessionUpdated { session }) => {
                assert_eq!(session.branch.as_deref(), Some("bts-x5m"));
                assert_eq!(
                    session.last_updated.as_deref(),
                    Some("2026-01-01T00:00:00+00:00")
                );
            }
            other => panic!("expected SessionUpdated, got {other:?}"),
        }
        assert!(rx.try_recv().is_err(), "one switch, one update");
        assert_eq!(branch(&state, "a").as_deref(), Some("bts-x5m"));
    }
}

// @spec SESS-051, STREAM-009
#[test]
fn a_branch_and_a_state_change_share_one_update() {
    let readings = Readings::default();
    readings.set("%1", on_branch(Some("active"), Some("new")));
    let state = app_state(&readings, vec![session_on_branch("a", Some("old"))]);
    own(&state, "%1", "a");
    let mut rx = state.lock().unwrap().broadcast_tx.subscribe();

    poll_state_shared(&state);

    let Ok(StateEvent::SessionUpdated { session }) = rx.try_recv() else {
        panic!("expected SessionUpdated");
    };
    assert_eq!(session.branch.as_deref(), Some("new"));
    assert_eq!(session.current_state.as_deref(), Some("active"));
    assert!(rx.try_recv().is_err());
}

// @spec SESS-051
#[test]
fn the_branch_updates_during_the_grace_window_and_on_an_unrecognised_screen() {
    let readings = Readings::default();
    let state = app_state(&readings, vec![session_on_branch("a", Some("one"))]);
    own(&state, "%1", "a");

    hook_handled(&state, "a", Duration::ZERO);
    readings.set("%1", on_branch(Some("active"), Some("two")));
    poll_state_shared(&state);
    assert_eq!(current(&state, "a").as_deref(), Some("idle"), "held");
    assert_eq!(branch(&state, "a").as_deref(), Some("two"));

    readings.set("%1", on_branch(None, Some("three")));
    poll_state_shared(&state);
    assert_eq!(branch(&state, "a").as_deref(), Some("three"));
}

// @spec SESS-052
#[test]
fn a_reading_with_no_branch_keeps_the_last_one() {
    let readings = Readings::default(); // %1 unset: unreadable
    let state = app_state(&readings, vec![session_on_branch("a", Some("kept"))]);
    own(&state, "%1", "a");
    poll_until_fallback(&state);
    assert_eq!(branch(&state, "a").as_deref(), Some("kept"));

    for shown in [Some("idle"), Some("waiting_for_user"), None] {
        readings.set("%1", on_branch(shown, None));
        poll_state_shared(&state);
        assert_eq!(branch(&state, "a").as_deref(), Some("kept"), "{shown:?}");
    }
}

// @spec SESS-053
#[test]
fn a_session_without_its_own_pane_keeps_its_branch() {
    let readings = Readings::default();
    readings.set("%1", on_branch(Some("idle"), Some("owners")));
    let mut no_pane = session_on_branch("no-pane", Some("registered"));
    no_pane.tmux_pane = None;
    let state = app_state(
        &readings,
        vec![
            session_on_branch("owner", Some("old")),
            session_on_branch("nested", Some("registered")),
            no_pane,
        ],
    );
    own(&state, "%1", "owner");

    poll_state_shared(&state);

    assert_eq!(branch(&state, "owner").as_deref(), Some("owners"));
    assert_eq!(branch(&state, "nested").as_deref(), Some("registered"));
    assert_eq!(branch(&state, "no-pane").as_deref(), Some("registered"));
}

// @spec SESS-038, SESS-051
#[test]
fn a_branch_read_before_a_request_or_a_change_of_owner_is_dropped() {
    type Interrupt = fn(&mut State);
    let interrupts: [Interrupt; 2] = [
        |s| s.tracking.record_write("a"),
        |s| s.tracking.claim_pane("%1", "someone-else"),
    ];
    for interrupt in interrupts {
        let state = app_state(
            &Readings::default(),
            vec![session_on_branch("a", Some("fresh"))],
        );
        own(&state, "%1", "a");
        let during = Arc::downgrade(&state);
        state.lock().unwrap().pane_reader = Arc::new(move |_pane: &str| {
            let state = during.upgrade().unwrap();
            interrupt(&mut state.lock().unwrap());
            on_branch(Some("idle"), Some("stale"))
        });

        poll_state_shared(&state);

        assert_eq!(branch(&state, "a").as_deref(), Some("fresh"));
    }
}

// @spec SESS-054
#[tokio::test(flavor = "multi_thread")]
async fn a_pane_that_shows_no_branch_is_logged_once_until_a_change_of_pane() {
    let readings = Readings::default();
    readings.set("%1", on_branch(Some("waiting_for_user"), None));
    readings.set("%2", on_branch(Some("active"), None));
    let state = app_state(&readings, vec![session_on_branch("nb", Some("kept"))]);
    own(&state, "%1", "nb");
    let logged = || {
        let lines = logs_of(|| {
            poll_state_shared(&state);
            poll_state_shared(&state);
        });
        count_matching(&lines, &["nb", "no whole branch name"])
    };

    assert_eq!(logged(), 0, "a dialog hides the status line");
    readings.set("%1", on_branch(Some("idle"), None));
    assert_eq!(logged(), 1);
    assert_eq!(logged(), 0, "already logged");

    let base = start_server(state.clone()).await;
    register_on_pane(&base, "nb", "%2", None).await;
    state.lock().unwrap().sessions.get_mut("nb").unwrap().branch = Some("kept".into());
    assert_eq!(logged(), 1, "new pane: logged again");
}

// @spec SESS-054
#[test]
fn a_session_with_no_branch_is_not_logged_for_showing_none() {
    let readings = Readings::default();
    readings.set("%1", on_branch(Some("idle"), None));
    let state = app_state(&readings, vec![session_on_branch("nb", None)]);
    own(&state, "%1", "nb");

    let lines = logs_of(|| poll_state_shared(&state));

    assert_eq!(count_matching(&lines, &["no whole branch name"]), 0);
}

// Relies on pane-reading § Git branch from the status line (PANE-022): the
// expected branch is whatever pane-reading reads from the capture.
// @spec SESS-051
#[test]
fn the_branch_pane_reading_finds_in_a_capture_becomes_the_sessions() {
    let reading = read_fixture("idle-done");
    let shown = reading.branch().map(str::to_string);
    assert!(shown.is_some());
    let readings = Readings::default();
    readings.set("%1", reading);
    let state = app_state(&readings, vec![session_on_branch("a", Some("old"))]);
    own(&state, "%1", "a");

    poll_state_shared(&state);

    assert_eq!(branch(&state, "a"), shown);
}

// ---------------------------------------------------------------------------
// Pane ownership
// ---------------------------------------------------------------------------

// @spec SESS-028, SESS-003
#[tokio::test(flavor = "multi_thread")]
async fn registration_claims_the_pane_before_reading_it() {
    let readings = Readings::default();
    readings.set("%7", readable("waiting_for_user", None));
    let state = app_state(&readings, vec![]);
    let base = start_server(state.clone()).await;
    let client = reqwest::Client::new();

    for id in ["first", "second"] {
        let mut req = common::session_add_request(id);
        req.tmux_pane = Some("%7".into());
        client
            .post(format!("{base}/session-add"))
            .json(&req)
            .send()
            .await
            .unwrap();
    }

    let guard = state.lock().unwrap();
    assert_eq!(
        guard.tracking.pane_owners.get("%7").map(String::as_str),
        Some("second")
    );
    assert_eq!(
        guard.sessions["second"].current_state.as_deref(),
        Some("waiting_for_user")
    );
}

async fn register_on_pane(base: &str, id: &str, pane: &str, pid: Option<u32>) {
    let mut req = common::session_add_request(id);
    req.tmux_pane = Some(pane.into());
    req.pid = pid;
    let status = reqwest::Client::new()
        .post(format!("{base}/session-add"))
        .json(&req)
        .send()
        .await
        .unwrap()
        .status();
    assert!(status.is_success(), "session-add {id}: {status}");
}

fn owner(state: &AppState, pane: &str) -> Option<String> {
    state
        .lock()
        .unwrap()
        .tracking
        .pane_owners
        .get(pane)
        .cloned()
}

// @spec REG-036
#[tokio::test(flavor = "multi_thread")]
async fn registration_finishes_when_the_client_disconnects_mid_request() {
    let state = app_state(&Readings::default(), vec![]);
    // A slow capture keeps the handler waiting with the pane already claimed.
    state.lock().unwrap().pane_reader = Arc::new(|_pane: &str| {
        std::thread::sleep(Duration::from_millis(600));
        readable("idle", None)
    });
    let base = start_server(state.clone()).await;

    let mut req = common::session_add_request("hasty");
    req.tmux_pane = Some("%5".into());
    let sent = reqwest::Client::new()
        .post(format!("{base}/session-add"))
        .timeout(Duration::from_millis(100))
        .json(&req)
        .send()
        .await;
    assert!(sent.is_err(), "the client gave up before the response");

    tokio::time::sleep(Duration::from_millis(1200)).await;
    let guard = state.lock().unwrap();
    assert_eq!(
        guard.tracking.pane_owners.get("%5").map(String::as_str),
        Some("hasty")
    );
    assert_eq!(
        guard
            .sessions
            .get("hasty")
            .and_then(|s| s.current_state.as_deref()),
        Some("idle"),
        "the claimed pane's owner was saved"
    );
}

// @spec SESS-028
#[tokio::test(flavor = "multi_thread")]
async fn a_live_owner_keeps_its_pane_against_a_different_process() {
    let readings = Readings::default();
    readings.set("%7", readable("waiting_for_permission", None));
    let state = app_state(&readings, vec![]);
    running(&state, &[100, 200]);
    let base = start_server(state.clone()).await;

    register_on_pane(&base, "outer", "%7", Some(100)).await;
    // A nested `claude -p` started from the outer session inherits its pane.
    register_on_pane(&base, "nested", "%7", Some(200)).await;

    assert_eq!(owner(&state, "%7").as_deref(), Some("outer"));
    assert_eq!(
        current(&state, "outer").as_deref(),
        Some("waiting_for_permission")
    );
    assert_eq!(
        current(&state, "nested").as_deref(),
        Some("active"),
        "no pane reading and no transcript: the registration default (SESS-003)"
    );
}

// @spec SESS-028
#[tokio::test(flavor = "multi_thread")]
async fn the_owners_own_process_takes_the_pane_over() {
    // `/resume` changes the session id inside the same process.
    let readings = Readings::default();
    let state = app_state(&readings, vec![]);
    running(&state, &[100]);
    let base = start_server(state.clone()).await;

    register_on_pane(&base, "before-resume", "%7", Some(100)).await;
    register_on_pane(&base, "after-resume", "%7", Some(100)).await;

    assert_eq!(owner(&state, "%7").as_deref(), Some("after-resume"));
}

// @spec SESS-028
#[tokio::test(flavor = "multi_thread")]
async fn an_owner_whose_process_is_gone_or_unknown_is_replaced() {
    let readings = Readings::default();
    let state = app_state(&readings, vec![]);
    running(&state, &[200, 300]);
    let base = start_server(state.clone()).await;

    // The owner's process has exited.
    register_on_pane(&base, "exited", "%1", Some(100)).await;
    register_on_pane(&base, "next", "%1", Some(200)).await;
    assert_eq!(owner(&state, "%1").as_deref(), Some("next"));

    // The owner's process was never recorded.
    register_on_pane(&base, "no-pid", "%2", None).await;
    register_on_pane(&base, "with-pid", "%2", Some(300)).await;
    assert_eq!(owner(&state, "%2").as_deref(), Some("with-pid"));

    // The newcomer's process is unknown.
    register_on_pane(&base, "live", "%3", Some(200)).await;
    register_on_pane(&base, "unknown", "%3", None).await;
    assert_eq!(owner(&state, "%3").as_deref(), Some("unknown"));
}

// @spec SESS-003
#[tokio::test(flavor = "multi_thread")]
async fn registration_with_an_unrecognised_screen_takes_the_transcript_state() {
    let dir = tempfile::tempdir().unwrap();
    let t = idle_transcript(&dir, "r.jsonl");
    let readings = Readings::default();
    readings.set("%8", unrecognised(Some("plan")));
    let state = app_state(&readings, vec![]);
    let base = start_server(state.clone()).await;

    let mut req = common::session_add_request("r");
    req.tmux_pane = Some("%8".into());
    req.transcript_path = Some(t);
    req.permission_mode = None;
    reqwest::Client::new()
        .post(format!("{base}/session-add"))
        .json(&req)
        .send()
        .await
        .unwrap();

    assert_eq!(current(&state, "r").as_deref(), Some("idle"));
    assert_eq!(mode(&state, "r").as_deref(), Some("plan"));
}

// @spec SESS-011
#[test]
fn a_discovered_session_with_an_unrecognised_screen_keeps_its_transcript_state() {
    let readings = Readings::default();
    readings.set("%4", unrecognised(None));
    let state = app_state(&readings, vec![]);

    register_discovered(
        &state,
        vec![session("d", Some("%4"), None, "waiting_for_user")],
    );

    assert_eq!(current(&state, "d").as_deref(), Some("waiting_for_user"));
}

// @spec SESS-028, SESS-011
#[test]
fn at_startup_the_newest_process_owns_a_shared_pane() {
    let dir = tempfile::tempdir().unwrap();
    let t_old = idle_transcript(&dir, "old.jsonl");
    let readings = Readings::default();
    readings.set("%3", readable("active", Some("plan")));
    let state = app_state(&readings, vec![]);

    // Discovery hands sessions over newest process first.
    register_discovered(
        &state,
        vec![
            session("newer", Some("%3"), None, "active"),
            session("older", Some("%3"), Some(&t_old), "idle"),
        ],
    );

    let guard = state.lock().unwrap();
    assert_eq!(
        guard.tracking.pane_owners.get("%3").map(String::as_str),
        Some("newer")
    );
    assert_eq!(
        guard.sessions["newer"].current_state.as_deref(),
        Some("active")
    );
    assert_eq!(
        guard.sessions["older"].current_state.as_deref(),
        Some("idle"),
        "not the pane's state"
    );
}

// @spec SESS-030
#[tokio::test(flavor = "multi_thread")]
async fn removing_the_owner_leaves_the_pane_without_one() {
    let dir = tempfile::tempdir().unwrap();
    let t = idle_transcript(&dir, "b.jsonl");
    let readings = Readings::default();
    readings.set("%1", readable("active", None));
    let state = app_state(
        &readings,
        vec![
            session("a", Some("%1"), None, "active"),
            session("b", Some("%1"), Some(&t), "active"),
        ],
    );
    own(&state, "%1", "a");
    let base = start_server(state.clone()).await;

    reqwest::Client::new()
        .post(format!("{base}/session-remove"))
        .json(&serde_json::json!({"session_id": "a"}))
        .send()
        .await
        .unwrap();

    assert!(
        !state
            .lock()
            .unwrap()
            .tracking
            .pane_owners
            .contains_key("%1")
    );
    poll_state_shared(&state);
    assert_eq!(
        current(&state, "b").as_deref(),
        Some("idle"),
        "b is not promoted to owner"
    );
}

// @spec SESS-030
#[test]
fn a_reaped_owner_leaves_the_pane_without_one() {
    let readings = Readings::default();
    // pid and cwd both null: stale on every sweep (REAP-006).
    let state = app_state(&readings, vec![session("a", Some("%1"), None, "idle")]);
    own(&state, "%1", "a");

    botsignal::reaper::run_sweep_shared(&state, &[]);
    botsignal::reaper::run_sweep_shared(&state, &[]);

    let guard = state.lock().unwrap();
    assert!(!guard.sessions.contains_key("a"));
    assert!(!guard.tracking.pane_owners.contains_key("%1"));
}

// ---------------------------------------------------------------------------
// Changing panes
// ---------------------------------------------------------------------------

/// Register a session with no tmux pane.
async fn register_without_pane(base: &str, id: &str, pid: Option<u32>) {
    let mut req = common::session_add_request(id);
    req.pid = pid;
    let status = reqwest::Client::new()
        .post(format!("{base}/session-add"))
        .json(&req)
        .send()
        .await
        .unwrap()
        .status();
    assert!(status.is_success(), "session-add {id}: {status}");
}

/// Log lines reporting that `id` changed state source, over `polls` polls.
fn source_changes(state: &AppState, id: &str, polls: usize) -> Vec<String> {
    let mut lines = logs_of(|| (0..polls).for_each(|_| poll_state_shared(state)));
    lines.retain(|l| l.contains(id) && l.contains("state source changed"));
    lines
}

// @spec SESS-045, REG-006
#[tokio::test(flavor = "multi_thread")]
async fn a_session_that_moves_leaves_its_old_pane_to_the_next_claude() {
    let readings = Readings::default();
    readings.set("%1", readable("waiting_for_permission", None));
    readings.set("%2", readable("idle", None));
    let state = app_state(&readings, vec![]);
    running(&state, &[100, 200, 300]);
    let base = start_server(state.clone()).await;

    register_on_pane(&base, "moved", "%1", Some(100)).await;
    register_on_pane(&base, "moved", "%2", Some(200)).await;
    assert_eq!(owner(&state, "%1"), None, "the old pane is given up");
    assert_eq!(owner(&state, "%2").as_deref(), Some("moved"));

    // The moved session's process still runs, in the other pane.
    register_on_pane(&base, "next", "%1", Some(300)).await;
    assert_eq!(owner(&state, "%1").as_deref(), Some("next"));
    assert_eq!(
        current(&state, "next").as_deref(),
        Some("waiting_for_permission"),
        "read from the pane"
    );
    assert_eq!(owner(&state, "%2").as_deref(), Some("moved"));
}

// @spec SESS-045
#[tokio::test(flavor = "multi_thread")]
async fn a_session_gives_up_its_old_pane_even_when_it_owns_no_new_one() {
    let readings = Readings::default();
    let state = app_state(&readings, vec![]);
    running(&state, &[100, 200]);
    let base = start_server(state.clone()).await;
    register_on_pane(&base, "outer", "%2", Some(100)).await;

    // The new pane stays with its live owner.
    register_on_pane(&base, "nested", "%1", Some(200)).await;
    register_on_pane(&base, "nested", "%2", Some(200)).await;
    assert_eq!(owner(&state, "%1"), None);
    assert_eq!(owner(&state, "%2").as_deref(), Some("outer"));

    // The new registration names no pane.
    register_on_pane(&base, "paneless", "%3", Some(200)).await;
    register_without_pane(&base, "paneless", Some(200)).await;
    assert_eq!(owner(&state, "%3"), None);
}

// @spec SESS-045
#[tokio::test(flavor = "multi_thread")]
async fn the_old_pane_is_kept_until_the_move_is_saved() {
    let readings = Readings::default();
    let state = app_state(&readings, vec![]);
    let base = start_server(state.clone()).await;
    register_on_pane(&base, "moved", "%1", Some(100)).await;

    // The new pane is read after it is taken and before the record is saved.
    let owners_during = Arc::new(Mutex::new(None));
    let (during, seen) = (state.clone(), owners_during.clone());
    state.lock().unwrap().pane_reader = Arc::new(move |_pane: &str| {
        *seen.lock().unwrap() = Some((owner(&during, "%1"), owner(&during, "%2")));
        readable("idle", None)
    });
    register_on_pane(&base, "moved", "%2", Some(100)).await;

    let both = Some((Some("moved".to_string()), Some("moved".to_string())));
    assert_eq!(*owners_during.lock().unwrap(), both);
    assert_eq!(owner(&state, "%1"), None, "given up once saved");
}

// @spec SESS-046
#[tokio::test(flavor = "multi_thread")]
async fn a_new_pane_starts_the_unreadable_count_afresh() {
    for through_no_pane in [false, true] {
        let readings = Readings::default(); // every pane is unreadable
        let state = app_state(&readings, vec![]);
        let base = start_server(state.clone()).await;
        register_on_pane(&base, "s", "%1", None).await;
        assert!(source_changes(&state, "s", 2).is_empty());

        if through_no_pane {
            register_without_pane(&base, "s", None).await;
            register_on_pane(&base, "s", "%1", None).await;
        } else {
            register_on_pane(&base, "s", "%2", None).await;
        }

        let held = source_changes(&state, "s", 2);
        assert!(held.is_empty(), "{through_no_pane}: {held:#?}");
        let fallback = source_changes(&state, "s", 1);
        assert_eq!(fallback.len(), 1, "{through_no_pane}: {fallback:#?}");
    }
}

// @spec SESS-047
#[tokio::test(flavor = "multi_thread")]
async fn registering_again_on_the_same_pane_keeps_the_unreadable_count() {
    let readings = Readings::default(); // %1 unset: unreadable
    let state = app_state(&readings, vec![]);
    let base = start_server(state.clone()).await;
    register_on_pane(&base, "s", "%1", None).await;
    assert!(source_changes(&state, "s", 2).is_empty());

    register_on_pane(&base, "s", "%1", None).await;

    let third = source_changes(&state, "s", 1);
    assert_eq!(third.len(), 1, "the third falls back: {third:#?}");
}

// @spec SESS-037, SESS-047
#[tokio::test(flavor = "multi_thread")]
async fn an_unrecognised_screen_is_logged_again_only_after_a_change_of_pane() {
    let readings = Readings::default();
    readings.set("%1", unrecognised(None));
    readings.set("%2", unrecognised(None));
    let state = app_state(&readings, vec![]);
    let base = start_server(state.clone()).await;
    let logged = || {
        let lines = logs_of(|| {
            poll_state_shared(&state);
            poll_state_shared(&state);
        });
        count_matching(&lines, &["unk", "unrecognised"])
    };

    register_on_pane(&base, "unk", "%1", None).await;
    assert_eq!(logged(), 1);
    register_on_pane(&base, "unk", "%1", None).await;
    assert_eq!(logged(), 0, "same pane: already logged");
    register_on_pane(&base, "unk", "%2", None).await;
    assert_eq!(logged(), 1, "new pane: logged again");
}

// @spec SESS-026
#[tokio::test(flavor = "multi_thread")]
async fn a_switch_back_to_an_unreadable_pane_is_not_logged_as_readable() {
    let readings = Readings::default(); // every pane is unreadable
    let state = app_state(&readings, vec![]);
    let base = start_server(state.clone()).await;
    register_without_pane(&base, "s", None).await;
    poll_state_shared(&state); // transcript: no pane

    register_on_pane(&base, "s", "%1", None).await;

    let lines = source_changes(&state, "s", 1);
    assert_eq!(lines.len(), 1, "{lines:#?}");
    assert_eq!(count_matching(&lines, &["pane readable"]), 0, "{lines:#?}");
}

// ---------------------------------------------------------------------------
// Registration and discovery
// ---------------------------------------------------------------------------

// @spec SESS-003
#[tokio::test(flavor = "multi_thread")]
async fn registration_takes_state_from_pane_then_transcript_then_active() {
    let dir = tempfile::tempdir().unwrap();
    let t = idle_transcript(&dir, "t.jsonl");
    let readings = Readings::default();
    readings.set("%1", readable("waiting_for_permission", None));
    let state = app_state(&readings, vec![]);
    let base = start_server(state.clone()).await;
    let client = reqwest::Client::new();

    let mut pane = common::session_add_request("pane");
    pane.tmux_pane = Some("%1".into());
    pane.transcript_path = Some(t.clone());
    let mut unreadable = common::session_add_request("unreadable");
    unreadable.tmux_pane = Some("%2".into());
    unreadable.transcript_path = Some(t.clone());
    let neither = common::session_add_request("neither");
    for req in [pane, unreadable, neither] {
        client
            .post(format!("{base}/session-add"))
            .json(&req)
            .send()
            .await
            .unwrap();
    }

    assert_eq!(
        current(&state, "pane").as_deref(),
        Some("waiting_for_permission")
    );
    assert_eq!(current(&state, "unreadable").as_deref(), Some("idle"));
    assert_eq!(current(&state, "neither").as_deref(), Some("active"));
}

// Relies on pane-reading § Capturing a pane (PANE-003): an invalid pane id
// reads as unreadable, so registration falls back to the transcript.
// @spec SESS-003
#[tokio::test(flavor = "multi_thread")]
async fn an_empty_pane_id_does_not_read_whichever_pane_tmux_considers_current() {
    let dir = tempfile::tempdir().unwrap();
    let t = dir.path().join("t.jsonl");
    // A user message: transcript inference says active.
    std::fs::write(&t, "{\"type\":\"user\",\"message\":{\"content\":\"hi\"}}\n").unwrap();
    let readings = Readings::default();
    let state = app_state(&readings, vec![]);
    // The real capture path, with a runner that would report an idle screen.
    state.lock().unwrap().pane_reader = Arc::new(|pane: &str| {
        botsignal::pane::read_pane(
            pane,
            &botsignal::tmux::NoopCommandRunner,
            &BranchPattern::default(),
        )
    });
    let base = start_server(state.clone()).await;

    let mut req = common::session_add_request("quoted");
    req.tmux_pane = Some(String::new());
    req.transcript_path = Some(t.to_string_lossy().into_owned());
    reqwest::Client::new()
        .post(format!("{base}/session-add"))
        .json(&req)
        .send()
        .await
        .unwrap();

    assert_eq!(current(&state, "quoted").as_deref(), Some("active"));
    assert_eq!(mode(&state, "quoted"), None);
}

// Relies on pane-reading § Permission mode from the status bar (PANE-020,
// PANE-021): the reading's mode fills the registration fallback.
// @spec REG-007
#[tokio::test(flavor = "multi_thread")]
async fn registration_takes_permission_mode_from_the_body_then_the_pane() {
    let dir = tempfile::tempdir().unwrap();
    // The transcript records a mode, which is no longer a source.
    let t = dir.path().join("t.jsonl");
    std::fs::write(
        &t,
        "{\"type\":\"user\",\"permissionMode\":\"plan\",\"message\":\"hi\"}\n",
    )
    .unwrap();
    let t = t.to_string_lossy().into_owned();
    let readings = Readings::default();
    readings.set("%1", read_fixture("mode-accept-edits"));
    let state = app_state(&readings, vec![]);
    let base = start_server(state.clone()).await;
    let client = reqwest::Client::new();

    let mut body = common::session_add_request("body");
    body.tmux_pane = Some("%1".into());
    body.permission_mode = Some("bypassPermissions".into());
    let mut pane = common::session_add_request("pane");
    pane.tmux_pane = Some("%1".into());
    let mut transcript_only = common::session_add_request("transcript-only");
    transcript_only.transcript_path = Some(t);
    for req in [body, pane, transcript_only] {
        client
            .post(format!("{base}/session-add"))
            .json(&req)
            .send()
            .await
            .unwrap();
    }

    assert_eq!(mode(&state, "body").as_deref(), Some("bypassPermissions"));
    assert_eq!(mode(&state, "pane").as_deref(), Some("acceptEdits"));
    assert_eq!(mode(&state, "transcript-only"), None);
}

// Relies on pane-reading § Permission mode from the status bar (PANE-020,
// PANE-021): the reading's mode is the discovered session's mode.
// @spec SESS-011, DISC-017
#[test]
fn a_discovered_session_takes_state_and_mode_from_one_pane_reading() {
    let readings = Readings::default();
    readings.set("%4", read_fixture("mode-plan"));
    let state = app_state(&readings, vec![]);

    register_discovered(&state, vec![session("d", Some("%4"), None, "active")]);

    assert_eq!(current(&state, "d").as_deref(), Some("idle"));
    assert_eq!(mode(&state, "d").as_deref(), Some("plan"));
    assert_eq!(readings.calls(), 1, "one capture for both");
}

// @spec SESS-011
#[test]
fn startup_pane_readings_run_concurrently() {
    let mut inner = State::with_platform(botsignal::platform::NoopPlatform);
    inner.pane_reader = Arc::new(|_pane: &str| {
        std::thread::sleep(Duration::from_millis(400));
        readable("idle", None)
    });
    let state: AppState = Arc::new(Mutex::new(inner));
    let found: Vec<Session> = (0..4)
        .map(|i| session(&format!("d{i}"), Some(&format!("%{i}")), None, "active"))
        .collect();

    let start = Instant::now();
    register_discovered(&state, found);
    let took = start.elapsed();

    assert!(
        took < Duration::from_millis(1200),
        "four 400 ms readings took {took:?}"
    );
    assert_eq!(current(&state, "d3").as_deref(), Some("idle"));
}

// @spec SESS-011
#[test]
fn a_discovered_session_with_an_unreadable_pane_keeps_its_transcript_state() {
    let readings = Readings::default();
    let state = app_state(&readings, vec![]);

    register_discovered(&state, vec![session("d", Some("%4"), None, "idle")]);

    assert_eq!(current(&state, "d").as_deref(), Some("idle"));
    assert_eq!(mode(&state, "d"), None);
}

// ---------------------------------------------------------------------------
// Logging
// ---------------------------------------------------------------------------

// @spec SESS-026
#[test]
fn a_switch_between_pane_and_transcript_is_logged_each_way() {
    let readings = Readings::default();
    readings.set("%1", readable("idle", None));
    let state = app_state(&readings, vec![session("sw", Some("%1"), None, "idle")]);
    own(&state, "%1", "sw");

    let lines = logs_of(|| {
        poll_state_shared(&state); // pane
        readings.0.lock().unwrap().clear();
        poll_until_fallback(&state); // transcript on the third
        poll_state_shared(&state); // still transcript: no new line
        readings.set("%1", readable("idle", None));
        poll_state_shared(&state); // pane again
    });

    assert_eq!(
        count_matching(&lines, &["sw", "state source", "transcript"]),
        2,
        "{lines:#?}"
    );
}

// @spec SESS-026
#[test]
fn an_unreadable_pane_on_the_first_poll_is_logged() {
    let readings = Readings::default();
    let state = app_state(&readings, vec![session("first", Some("%1"), None, "idle")]);
    own(&state, "%1", "first");

    let held = logs_of(|| {
        poll_state_shared(&state);
        poll_state_shared(&state);
    });
    assert_eq!(
        count_matching(&held, &["first", "state source"]),
        0,
        "nothing to log while the state is held: {held:#?}"
    );

    let lines = logs_of(|| poll_state_shared(&state));
    assert_eq!(
        count_matching(&lines, &["first", "state source"]),
        1,
        "{lines:#?}"
    );
}

// @spec SESS-027
#[test]
fn a_session_without_a_pane_is_logged_once() {
    let readings = Readings::default();
    let state = app_state(&readings, vec![session("nopane", None, None, "idle")]);

    let lines = logs_of(|| {
        poll_state_shared(&state);
        poll_state_shared(&state);
    });

    assert_eq!(
        count_matching(&lines, &["nopane", "no tmux pane"]),
        1,
        "{lines:#?}"
    );
}

// @spec SESS-039
#[test]
fn a_session_on_a_pane_no_one_owns_is_logged_once() {
    let readings = Readings::default();
    readings.set("%9", readable("active", None));
    // No `own(...)`: the pane's owner was removed (SESS-030).
    let state = app_state(&readings, vec![session("orphan", Some("%9"), None, "idle")]);

    let lines = logs_of(|| {
        poll_state_shared(&state);
        poll_state_shared(&state);
        poll_state_shared(&state);
    });

    assert_eq!(
        count_matching(&lines, &["orphan", "%9", "no owner"]),
        1,
        "{lines:#?}"
    );
    assert_eq!(readings.calls(), 0, "an unowned pane is not read");
}

// @spec SESS-029
#[test]
fn a_pane_conflict_is_logged_once_per_pair_of_sessions() {
    let readings = Readings::default();
    let state = app_state(
        &readings,
        vec![
            session("owner1", Some("%1"), None, "idle"),
            session("owner2", Some("%1"), None, "idle"),
            session("other", Some("%1"), None, "idle"),
        ],
    );
    own(&state, "%1", "owner1");

    let lines = logs_of(|| {
        poll_state_shared(&state);
        poll_state_shared(&state);
        own(&state, "%1", "owner2");
        poll_state_shared(&state);
    });

    assert_eq!(
        count_matching(&lines, &["other", "owner1", "owned by"]),
        1,
        "{lines:#?}"
    );
    assert_eq!(
        count_matching(&lines, &["other", "owner2", "owned by"]),
        1,
        "{lines:#?}"
    );
}

// ---------------------------------------------------------------------------
// Poller timing and bookkeeping
// ---------------------------------------------------------------------------

// @spec SESS-018
#[tokio::test(flavor = "multi_thread")]
async fn each_poll_starts_two_seconds_after_the_previous_one_finishes() {
    assert_eq!(POLL_INTERVAL, Duration::from_secs(2));

    // Each capture takes 700 ms; record when each starts and ends.
    let spans: Arc<Mutex<Vec<(Instant, Instant)>>> = Arc::default();
    let record = spans.clone();
    let mut inner = State::with_platform(botsignal::platform::NoopPlatform);
    inner.pane_reader = Arc::new(move |_pane: &str| {
        let start = Instant::now();
        std::thread::sleep(Duration::from_millis(700));
        record.lock().unwrap().push((start, Instant::now()));
        readable("idle", None)
    });
    inner
        .sessions
        .insert("t".into(), session("t", Some("%1"), None, "idle"));
    inner.tracking.claim_pane("%1", "t");
    let state: AppState = Arc::new(Mutex::new(inner));
    let spawned = Instant::now();
    state_poller::spawn_state_poller(state.clone());

    // Two full cycles take at least 2 + 0.7 + 2 + 0.7 seconds.
    while spans.lock().unwrap().len() < 2 {
        assert!(
            spawned.elapsed() < Duration::from_secs(20),
            "poller stalled"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let spans = spans.lock().unwrap();
    assert!(
        spans[0].0 - spawned >= POLL_INTERVAL,
        "first poll came early"
    );
    assert!(
        spans[1].0 - spans[0].1 >= POLL_INTERVAL,
        "second poll started {:?} after the first finished",
        spans[1].0 - spans[0].1
    );
}

// @spec SESS-033
#[test]
fn pane_readings_in_one_cycle_run_concurrently() {
    let slow: PaneReader = Arc::new(|_pane: &str| {
        std::thread::sleep(Duration::from_millis(400));
        PaneReading::Readable(Classification {
            state: Some("idle"),
            permission_mode: None,
            branch: None,
        })
    });
    let mut inner = State::with_platform(botsignal::platform::NoopPlatform);
    inner.pane_reader = slow;
    for i in 0..4 {
        let id = format!("s{i}");
        let pane = format!("%{i}");
        inner
            .sessions
            .insert(id.clone(), session(&id, Some(&pane), None, "idle"));
        inner.tracking.pane_owners.insert(pane, id);
    }
    let state: AppState = Arc::new(Mutex::new(inner));

    let start = Instant::now();
    poll_state_shared(&state);
    let took = start.elapsed();

    assert!(
        took < Duration::from_millis(1200),
        "four 400 ms captures took {took:?}"
    );
}

// @spec SESS-032
#[tokio::test(flavor = "multi_thread")]
async fn bookkeeping_does_not_appear_in_status() {
    let readings = Readings::default();
    readings.set("%1", readable("idle", Some("auto")));
    let state = app_state(&readings, vec![]);
    register_discovered(&state, vec![session("k", Some("%1"), None, "idle")]);
    hook_handled(&state, "k", Duration::from_millis(10));
    poll_state_shared(&state);
    let base = start_server(state.clone()).await;

    let raw: serde_json::Value = reqwest::get(format!("{base}/status"))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let keys: Vec<String> = raw["claudes"][0]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    let expected: Vec<String> = serde_json::to_value(common::session("x"))
        .unwrap()
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    for key in &keys {
        assert!(
            expected.contains(key) || key == "last_lines",
            "unexpected key {key} in /status"
        );
    }
    let _: StatusResponse = serde_json::from_value(raw).unwrap();
}
