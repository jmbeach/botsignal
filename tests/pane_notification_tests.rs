//! Notifications for state changes the pane detects, the dismissals that keep
//! one notification per session for its current state, and the poller's and
//! `/state-update`'s reports that drive them. The platform is a recording
//! double that keeps a pending notification per session the way the platform
//! segment states it (a send replaces, a dismiss clears), so the
//! already-showing check can be driven without a window server.

mod common;

use std::collections::HashMap;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use botsignal::models::{AppState, PaneReader, Session, State};
use botsignal::notify;
use botsignal::pane::{Classification, PaneReading, UnreadableReason};
use botsignal::platform::Platform;
use botsignal::state_poller::poll_state_shared;
use botsignal::tmux::TmuxContext;

// ---------------------------------------------------------------------------
// Recording platform
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Call {
    Suppress {
        pane: Option<String>,
        terminal_app: String,
    },
    HasPending {
        session: String,
        state: String,
    },
    Send {
        session: String,
        state: String,
        title: String,
        message: String,
        subtitle: Option<String>,
        sound: Option<String>,
    },
    Dismiss {
        session: String,
    },
    DismissBefore {
        session: String,
        before: Instant,
    },
}

#[derive(Clone, Default)]
struct Recorder {
    calls: Arc<Mutex<Vec<Call>>>,
    suppress: Arc<AtomicBool>,
    /// The state each session's pending notification announces.
    pending: Arc<Mutex<HashMap<String, String>>>,
}

impl Recorder {
    fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }
    fn clear(&self) {
        self.calls.lock().unwrap().clear();
    }
    fn sends(&self) -> Vec<Call> {
        self.calls()
            .into_iter()
            .filter(|c| matches!(c, Call::Send { .. }))
            .collect()
    }
    fn dismissals(&self) -> usize {
        self.calls()
            .iter()
            .filter(|c| matches!(c, Call::Dismiss { .. } | Call::DismissBefore { .. }))
            .count()
    }
    /// The times passed to `dismiss_notification_sent_before`, in call order.
    fn dismissed_before(&self) -> Vec<Instant> {
        self.calls()
            .iter()
            .filter_map(|c| match c {
                Call::DismissBefore { before, .. } => Some(*before),
                _ => None,
            })
            .collect()
    }
    fn asked_pending(&self) -> bool {
        self.calls()
            .iter()
            .any(|c| matches!(c, Call::HasPending { .. }))
    }
    fn showing(&self, session: &str, state: &str) {
        self.pending
            .lock()
            .unwrap()
            .insert(session.to_string(), state.to_string());
    }
    fn suppressing(&self, on: bool) {
        self.suppress.store(on, Ordering::SeqCst);
    }
}

struct RecordingPlatform(Recorder);

impl Platform for RecordingPlatform {
    fn check_prerequisites(&self) {}
    fn send_notification(
        &self,
        title: &str,
        subtitle: Option<&str>,
        message: &str,
        session_id: &str,
        _pane_id: Option<&str>,
        _terminal_app: &str,
        sound: Option<&str>,
        state: &str,
    ) {
        self.0.calls.lock().unwrap().push(Call::Send {
            session: session_id.to_string(),
            state: state.to_string(),
            title: title.to_string(),
            message: message.to_string(),
            subtitle: subtitle.map(str::to_string),
            sound: sound.map(str::to_string),
        });
        self.0.showing(session_id, state);
    }
    fn run_poll_loop(&self) {}
    fn navigate_to_pane(&self, _: &str, _: &str) -> Result<(), std::io::Error> {
        Ok(())
    }
    fn should_suppress_notification(&self, tmux_pane: Option<&str>, terminal_app: &str) -> bool {
        self.0.calls.lock().unwrap().push(Call::Suppress {
            pane: tmux_pane.map(str::to_string),
            terminal_app: terminal_app.to_string(),
        });
        self.0.suppress.load(Ordering::SeqCst)
    }
    fn dismiss_notification(&self, session_id: &str) {
        self.0.calls.lock().unwrap().push(Call::Dismiss {
            session: session_id.to_string(),
        });
        self.0.pending.lock().unwrap().remove(session_id);
    }
    fn dismiss_notification_sent_before(&self, session_id: &str, before: Instant) {
        self.0.calls.lock().unwrap().push(Call::DismissBefore {
            session: session_id.to_string(),
            before,
        });
        self.0.pending.lock().unwrap().remove(session_id);
    }
    fn has_pending_notification(&self, session_id: &str, state: &str) -> bool {
        self.0.calls.lock().unwrap().push(Call::HasPending {
            session: session_id.to_string(),
            state: state.to_string(),
        });
        self.0
            .pending
            .lock()
            .unwrap()
            .get(session_id)
            .map(String::as_str)
            == Some(state)
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Pane readings keyed by pane id; a pane not in the map reads as unreadable.
#[derive(Clone, Default)]
struct Readings(Arc<Mutex<HashMap<String, PaneReading>>>);

impl Readings {
    fn set(&self, pane: &str, state: &'static str) {
        self.0.lock().unwrap().insert(
            pane.to_string(),
            PaneReading::Readable(Classification {
                state: Some(state),
                permission_mode: None,
                branch: None,
            }),
        );
    }
    fn unreadable(&self, pane: &str) {
        self.0.lock().unwrap().remove(pane);
    }
    fn reader(&self) -> PaneReader {
        let map = self.0.clone();
        Arc::new(move |pane: &str| {
            map.lock()
                .unwrap()
                .get(pane)
                .cloned()
                .unwrap_or(PaneReading::Unreadable(UnreadableReason::CaptureFailed))
        })
    }
}

const PANE: &str = "%7";
const ID: &str = "s1";

fn session(id: &str, pane: Option<&str>, current: &str) -> Session {
    Session {
        tmux_pane: pane.map(str::to_string),
        current_state: Some(current.to_string()),
        terminal_app: Some("Ghostty".to_string()),
        ..common::session(id)
    }
}

fn app_state(recorder: &Recorder, readings: &Readings, sessions: Vec<Session>) -> AppState {
    let mut state = State::with_platform(RecordingPlatform(recorder.clone()));
    state.pane_reader = readings.reader();
    for s in sessions {
        if let Some(pane) = &s.tmux_pane {
            state
                .tracking
                .pane_owners
                .insert(pane.clone(), s.session_id.clone());
        }
        state.sessions.insert(s.session_id.clone(), s);
    }
    Arc::new(Mutex::new(state))
}

/// A session on its own pane, in `current`, with no recorded state source.
fn one_session(recorder: &Recorder, current: &str) -> (AppState, Readings) {
    let readings = Readings::default();
    let state = app_state(recorder, &readings, vec![session(ID, Some(PANE), current)]);
    (state, readings)
}

/// Poll once with the pane showing the session's current state, so the
/// poller has recorded the pane as its source, then forget the calls made.
fn settle_on_pane(
    state: &AppState,
    readings: &Readings,
    recorder: &Recorder,
    current: &'static str,
) {
    readings.set(PANE, current);
    poll_state_shared(state);
    recorder.clear();
}

fn current(state: &AppState, id: &str) -> Option<String> {
    state
        .lock()
        .unwrap()
        .sessions
        .get(id)
        .and_then(|s| s.current_state.clone())
}

fn resolver_returning(state: &AppState, session_name: &str, window_name: &str) {
    let ctx = TmuxContext {
        session_name: session_name.to_string(),
        window_name: window_name.to_string(),
    };
    state.lock().unwrap().tmux_resolver = Arc::new(move |_| Some(ctx.clone()));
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

fn logs_of(f: impl FnOnce()) -> String {
    let buffer = Arc::new(Mutex::new(Vec::new()));
    let writer = buffer.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || LogCapture(writer.clone()))
        .with_max_level(tracing::Level::INFO)
        .with_ansi(false)
        .finish();
    tracing::subscriber::with_default(subscriber, f);
    let bytes = buffer.lock().unwrap();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Settings-file sound tests share the process environment.
static ENV_MUTEX: Mutex<()> = Mutex::new(());

async fn start_server(state: AppState) -> String {
    let app = botsignal::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

async fn post_notify(base: &str, ntype: Option<&str>) {
    let resp = reqwest::Client::new()
        .post(format!("{base}/notify"))
        .json(&serde_json::json!({
            "session_id": ID,
            "message": "m",
            "title": "t",
            "notification_type": ntype,
            "tmux_pane": PANE,
        }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
}

async fn post_state_update(base: &str, value: &str) {
    let resp = reqwest::Client::new()
        .post(format!("{base}/state-update"))
        .json(&serde_json::json!({ "session_id": ID, "state": value }))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
}

// ---------------------------------------------------------------------------
// Which reports do anything (notifications)
// ---------------------------------------------------------------------------

// @spec NOTIF-025
#[test]
fn a_report_for_an_untracked_session_does_nothing() {
    let recorder = Recorder::default();
    let (state, _) = one_session(&recorder, "idle");
    notify::pane_change(&state, "gone", "idle", Instant::now());
    notify::pane_change(&state, "gone", "active", Instant::now());
    assert_eq!(recorder.calls(), vec![]);
}

// @spec NOTIF-025
#[test]
fn a_report_for_a_session_that_has_moved_on_does_nothing() {
    let recorder = Recorder::default();
    let (state, _) = one_session(&recorder, "waiting_for_permission");
    notify::pane_change(&state, ID, "idle", Instant::now());
    notify::pane_change(&state, ID, "active", Instant::now());
    assert_eq!(recorder.calls(), vec![]);
}

// @spec NOTIF-026
#[test]
fn suppression_is_decided_against_the_sessions_pane_before_asking_what_is_pending() {
    let recorder = Recorder::default();
    let (state, _) = one_session(&recorder, "idle");
    notify::pane_change(&state, ID, "idle", Instant::now());
    let calls = recorder.calls();
    assert_eq!(
        calls[0],
        Call::Suppress {
            pane: Some(PANE.to_string()),
            terminal_app: "Ghostty".to_string(),
        }
    );
    assert_eq!(
        calls[1],
        Call::HasPending {
            session: ID.to_string(),
            state: "idle".to_string(),
        }
    );
}

// @spec NOTIF-026
#[test]
fn the_tmux_sentinel_suppresses_against_the_default_terminal() {
    let recorder = Recorder::default();
    let readings = Readings::default();
    let s = Session {
        terminal_app: Some("tmux".to_string()),
        ..session(ID, Some(PANE), "idle")
    };
    let state = app_state(&recorder, &readings, vec![s]);
    let default_terminal = state.lock().unwrap().terminal_app.clone();
    notify::pane_change(&state, ID, "idle", Instant::now());
    assert_eq!(
        recorder.calls()[0],
        Call::Suppress {
            pane: Some(PANE.to_string()),
            terminal_app: default_terminal,
        }
    );
}

// @spec NOTIF-020, NOTIF-026, NOTIF-018
#[test]
fn a_suppressed_change_dismisses_what_is_showing_and_sends_nothing() {
    let recorder = Recorder::default();
    let (state, _) = one_session(&recorder, "waiting_for_user");
    recorder.showing(ID, "idle");
    recorder.suppressing(true);
    let logs = logs_of(|| notify::pane_change(&state, ID, "waiting_for_user", Instant::now()));
    assert_eq!(recorder.dismissals(), 1);
    assert_eq!(recorder.sends(), vec![]);
    assert!(
        !recorder.asked_pending(),
        "a suppressed change must not ask what is pending"
    );
    assert!(
        logs.contains("suppressed") && logs.contains(ID),
        "suppression should be logged at info with the session: {logs}"
    );
}

// @spec NOTIF-027
#[test]
fn a_notification_already_showing_for_the_same_state_is_left_alone() {
    let recorder = Recorder::default();
    let (state, _) = one_session(&recorder, "idle");
    recorder.showing(ID, "idle");
    notify::pane_change(&state, ID, "idle", Instant::now());
    assert_eq!(recorder.sends(), vec![]);
    assert_eq!(recorder.dismissals(), 0);
}

// @spec NOTIF-028
#[test]
fn a_notification_for_another_state_is_replaced() {
    let recorder = Recorder::default();
    let (state, _) = one_session(&recorder, "waiting_for_permission");
    recorder.showing(ID, "idle");
    notify::pane_change(&state, ID, "waiting_for_permission", Instant::now());
    let sends = recorder.sends();
    assert_eq!(sends.len(), 1);
    assert!(
        matches!(&sends[0], Call::Send { session, state, .. } if session == ID && state == "waiting_for_permission")
    );
}

// @spec NOTIF-028
#[test]
fn with_nothing_showing_one_notification_is_sent() {
    let recorder = Recorder::default();
    let (state, _) = one_session(&recorder, "waiting_for_user");
    notify::pane_change(&state, ID, "waiting_for_user", Instant::now());
    let sends = recorder.sends();
    assert_eq!(sends.len(), 1);
    assert!(matches!(&sends[0], Call::Send { state, .. } if state == "waiting_for_user"));
}

// ---------------------------------------------------------------------------
// Content of a pane-detected notification
// ---------------------------------------------------------------------------

/// Send a pane-detected notification into `new_state` with a settings file
/// that sets a default sound and per-type overrides; return the send and the
/// settings path.
fn send_with_sounds(new_state: &str) -> (Call, std::path::PathBuf, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    std::fs::write(
        &path,
        "sound = \"Ping\"\n[sound_overrides]\nstop = \"Hero\"\npermission_prompt = \"Glass\"\nelicitation_dialog = \"Pop\"\n",
    )
    .unwrap();
    unsafe {
        std::env::set_var("BOTSIGNAL_CONFIG", &path);
        std::env::remove_var("BOTSIGNAL_SOUND");
    }
    let recorder = Recorder::default();
    let (state, _) = one_session(&recorder, new_state);
    notify::pane_change(&state, ID, new_state, Instant::now());
    let sends = recorder.sends();
    assert_eq!(sends.len(), 1, "expected one send for {new_state}");
    (sends[0].clone(), path, dir)
}

fn content(call: &Call) -> (&str, &str, Option<&str>) {
    match call {
        Call::Send {
            title,
            message,
            sound,
            ..
        } => (title, message, sound.as_deref()),
        other => panic!("not a send: {other:?}"),
    }
}

// @spec NOTIF-029
#[test]
fn an_idle_notification_reads_claude_finished_with_the_stop_sound() {
    let _env = ENV_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    let (call, _path, _dir) = send_with_sounds("idle");
    let expected = Some("Hero");
    assert_eq!(
        content(&call),
        ("Claude finished", "Waiting for your next prompt", expected)
    );
}

// @spec NOTIF-030
#[test]
fn a_permission_notification_uses_the_permission_prompt_sound() {
    let _env = ENV_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    let (call, _path, _dir) = send_with_sounds("waiting_for_permission");
    let expected = Some("Glass");
    assert_eq!(
        content(&call),
        (
            "Claude needs permission",
            "Waiting for you to approve a tool",
            expected
        )
    );
}

// @spec NOTIF-031
#[test]
fn a_question_notification_uses_the_sound_for_no_type() {
    let _env = ENV_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    let (call, _path, _dir) = send_with_sounds("waiting_for_user");
    let expected = Some("Ping");
    assert_eq!(
        content(&call),
        ("Claude has a question", "Waiting for your answer", expected)
    );
}

fn subtitle_of(recorder: &Recorder) -> Option<String> {
    match &recorder.sends()[0] {
        Call::Send { subtitle, .. } => subtitle.clone(),
        _ => unreachable!(),
    }
}

// @spec NOTIF-032
#[test]
fn the_subtitle_names_the_sessions_tmux_session_and_window() {
    let recorder = Recorder::default();
    let (state, _) = one_session(&recorder, "idle");
    resolver_returning(&state, "work", "api");
    notify::pane_change(&state, ID, "idle", Instant::now());
    assert_eq!(subtitle_of(&recorder).as_deref(), Some("work [api]"));
}

// @spec NOTIF-032
#[test]
fn an_empty_window_name_leaves_the_tmux_session_alone_in_the_subtitle() {
    let recorder = Recorder::default();
    let (state, _) = one_session(&recorder, "idle");
    resolver_returning(&state, "work", "");
    notify::pane_change(&state, ID, "idle", Instant::now());
    assert_eq!(subtitle_of(&recorder).as_deref(), Some("work"));
}

// @spec NOTIF-032
#[test]
fn an_unresolvable_pane_gives_no_subtitle() {
    let recorder = Recorder::default();
    let (state, _) = one_session(&recorder, "idle");
    notify::pane_change(&state, ID, "idle", Instant::now());
    assert_eq!(subtitle_of(&recorder), None);
}

// ---------------------------------------------------------------------------
// Becoming active
// ---------------------------------------------------------------------------

// @spec NOTIF-033
#[test]
fn a_pane_change_into_active_dismisses_without_a_suppression_check() {
    let recorder = Recorder::default();
    let (state, _) = one_session(&recorder, "active");
    let seen = Instant::now();
    notify::pane_change(&state, ID, "active", seen);
    assert_eq!(
        recorder.calls(),
        vec![Call::DismissBefore {
            session: ID.to_string(),
            before: seen
        }]
    );
}

// @spec NOTIF-034
#[test]
fn becoming_active_through_a_hook_dismisses() {
    let recorder = Recorder::default();
    let (state, _) = one_session(&recorder, "active");
    let written = Instant::now();
    notify::became_active(&state, ID, written);
    assert_eq!(
        recorder.calls(),
        vec![Call::DismissBefore {
            session: ID.to_string(),
            before: written
        }]
    );
}

// ---------------------------------------------------------------------------
// The /notify path
// ---------------------------------------------------------------------------

// @spec NOTIF-014
#[tokio::test]
async fn an_unsuppressed_notify_makes_exactly_one_send() {
    let recorder = Recorder::default();
    let (state, _) = one_session(&recorder, "active");
    let base = start_server(state).await;
    post_notify(&base, Some("stop")).await;
    assert_eq!(recorder.sends().len(), 1);
    assert_eq!(recorder.dismissals(), 0);
}

// @spec NOTIF-014, NOTIF-020
#[tokio::test]
async fn a_suppressed_notify_makes_exactly_one_dismissal() {
    let recorder = Recorder::default();
    recorder.suppressing(true);
    let (state, _) = one_session(&recorder, "active");
    let base = start_server(state).await;
    recorder.showing(ID, "waiting_for_user");
    post_notify(&base, Some("stop")).await;
    assert_eq!(recorder.sends(), vec![]);
    assert_eq!(recorder.dismissals(), 1);
}

/// Pins notifications' reliance on session-state's type mapping
/// (`session-state` § State transition sources): the announced state is
/// whatever state the request leaves the session in.
// @spec NOTIF-023
#[tokio::test]
async fn a_notify_announces_the_state_its_type_moves_the_session_to() {
    for ntype in [
        Some("stop"),
        Some("idle_prompt"),
        Some("auth_success"),
        Some("permission_prompt"),
        Some("elicitation_dialog"),
        Some("something_new"),
        None,
    ] {
        let recorder = Recorder::default();
        let (state, _) = one_session(&recorder, "active");
        let base = start_server(state.clone()).await;
        post_notify(&base, ntype).await;
        let moved_to = current(&state, ID).unwrap();
        let sends = recorder.sends();
        assert_eq!(sends.len(), 1, "{ntype:?}");
        assert!(
            matches!(&sends[0], Call::Send { state, .. } if *state == moved_to),
            "{ntype:?} should announce {moved_to}, got {:?}",
            sends[0]
        );
    }
}

// @spec NOTIF-024
#[tokio::test]
async fn a_notify_replaces_even_when_the_same_state_is_showing() {
    let recorder = Recorder::default();
    let (state, _) = one_session(&recorder, "active");
    recorder.showing(ID, "idle");
    let base = start_server(state).await;
    post_notify(&base, Some("stop")).await;
    assert_eq!(recorder.sends().len(), 1);
    assert!(!recorder.asked_pending());
}

// ---------------------------------------------------------------------------
// What the poller reports (session-state)
// ---------------------------------------------------------------------------

// @spec SESS-040, NOTIF-028
#[test]
fn a_change_read_from_the_pane_after_a_pane_cycle_is_reported() {
    let recorder = Recorder::default();
    let (state, readings) = one_session(&recorder, "active");
    settle_on_pane(&state, &readings, &recorder, "active");
    readings.set(PANE, "waiting_for_permission");
    poll_state_shared(&state);
    let sends = recorder.sends();
    assert_eq!(sends.len(), 1);
    assert!(matches!(&sends[0], Call::Send { state, .. } if state == "waiting_for_permission"));
}

// @spec SESS-040, NOTIF-033
#[test]
fn a_change_into_active_read_from_the_pane_is_reported() {
    let recorder = Recorder::default();
    let (state, readings) = one_session(&recorder, "idle");
    settle_on_pane(&state, &readings, &recorder, "idle");
    readings.set(PANE, "active");
    let start = Instant::now();
    poll_state_shared(&state);
    let end = Instant::now();
    let times = recorder.dismissed_before();
    assert_eq!(times.len(), 1);
    assert!(start <= times[0] && times[0] <= end);
}

// @spec SESS-041
#[test]
fn a_sessions_first_pane_reading_is_not_reported() {
    let recorder = Recorder::default();
    let (state, readings) = one_session(&recorder, "active");
    readings.set(PANE, "idle");
    poll_state_shared(&state);
    assert_eq!(current(&state, ID).as_deref(), Some("idle"));
    assert_eq!(recorder.calls(), vec![]);
}

// @spec SESS-041
#[test]
fn a_change_inferred_from_the_transcript_is_not_reported() {
    let recorder = Recorder::default();
    let dir = tempfile::tempdir().unwrap();
    let transcript = dir.path().join("t.jsonl");
    std::fs::write(
        &transcript,
        "{\"type\":\"assistant\",\"uuid\":\"u1\",\"message\":{\"stop_reason\":\"end_turn\",\"content\":[]}}\n",
    )
    .unwrap();
    let s = Session {
        transcript_path: Some(transcript.to_string_lossy().into_owned()),
        ..session(ID, None, "active")
    };
    let state = app_state(&recorder, &Readings::default(), vec![s]);
    poll_state_shared(&state);
    poll_state_shared(&state);
    assert_eq!(current(&state, ID).as_deref(), Some("idle"));
    assert_eq!(recorder.calls(), vec![]);
}

// @spec SESS-044, NOTIF-033
#[test]
fn a_move_into_active_inferred_from_the_transcript_is_reported() {
    let recorder = Recorder::default();
    let dir = tempfile::tempdir().unwrap();
    let transcript = dir.path().join("t.jsonl");
    std::fs::write(
        &transcript,
        "{\"type\":\"user\",\"uuid\":\"u1\",\"message\":{\"role\":\"user\",\"content\":\"go on\"}}\n",
    )
    .unwrap();
    let s = Session {
        transcript_path: Some(transcript.to_string_lossy().into_owned()),
        ..session(ID, None, "idle")
    };
    let state = app_state(&recorder, &Readings::default(), vec![s]);
    poll_state_shared(&state);
    poll_state_shared(&state);
    assert_eq!(current(&state, ID).as_deref(), Some("active"));
    assert_eq!(recorder.dismissed_before().len(), 1);
    assert!(recorder.sends().is_empty());
}

// @spec SESS-041
#[test]
fn the_first_pane_reading_after_the_transcript_fallback_is_not_reported() {
    let recorder = Recorder::default();
    let (state, readings) = one_session(&recorder, "active");
    settle_on_pane(&state, &readings, &recorder, "active");
    readings.unreadable(PANE);
    for _ in 0..3 {
        poll_state_shared(&state);
    }
    recorder.clear();
    readings.set(PANE, "idle");
    poll_state_shared(&state);
    assert_eq!(current(&state, ID).as_deref(), Some("idle"));
    assert_eq!(recorder.calls(), vec![]);
}

// @spec SESS-044, NOTIF-033
#[test]
fn the_first_pane_reading_after_the_fallback_reports_a_move_into_active() {
    let recorder = Recorder::default();
    let (state, readings) = one_session(&recorder, "idle");
    settle_on_pane(&state, &readings, &recorder, "idle");
    readings.unreadable(PANE);
    for _ in 0..3 {
        poll_state_shared(&state);
    }
    recorder.clear();
    readings.set(PANE, "active");
    poll_state_shared(&state);
    assert_eq!(current(&state, ID).as_deref(), Some("active"));
    assert_eq!(recorder.dismissals(), 1);
    assert!(recorder.sends().is_empty());
}

// @spec SESS-041
#[test]
fn an_update_dropped_in_the_apply_phase_is_not_reported() {
    let recorder = Recorder::default();
    let (state, readings) = one_session(&recorder, "active");
    settle_on_pane(&state, &readings, &recorder, "active");
    // A request writes the session's record while its pane is being read.
    let weak = Arc::downgrade(&state);
    state.lock().unwrap().pane_reader = Arc::new(move |_pane: &str| {
        if let Some(state) = weak.upgrade() {
            state.lock().unwrap().tracking.record_write(ID);
        }
        PaneReading::Readable(Classification {
            state: Some("idle"),
            permission_mode: None,
            branch: None,
        })
    });
    poll_state_shared(&state);
    assert_eq!(current(&state, ID).as_deref(), Some("active"));
    assert_eq!(recorder.calls(), vec![]);
}

// @spec SESS-043
#[test]
fn a_cycle_the_grace_window_holds_back_still_records_the_pane() {
    let recorder = Recorder::default();
    // A hook has just been handled, so the first cycle's reading is held back.
    let (state, readings) = one_session(&recorder, "active");
    state
        .lock()
        .unwrap()
        .tracking
        .last_hook_at
        .insert(ID.to_string(), std::time::Instant::now());
    readings.set(PANE, "idle");
    poll_state_shared(&state);
    assert_eq!(current(&state, ID).as_deref(), Some("active"));
    assert_eq!(recorder.calls(), vec![]);
    // After the window, the same reading applies and counts as pane-detected.
    let past = std::time::Instant::now()
        .checked_sub(botsignal::state_poller::HOOK_GRACE + Duration::from_secs(1))
        .unwrap();
    state
        .lock()
        .unwrap()
        .tracking
        .last_hook_at
        .insert(ID.to_string(), past);
    poll_state_shared(&state);
    assert_eq!(recorder.sends().len(), 1);
}

// @spec SESS-043
#[tokio::test]
async fn hook_requests_do_not_reset_the_recorded_source() {
    let recorder = Recorder::default();
    let (state, readings) = one_session(&recorder, "active");
    settle_on_pane(&state, &readings, &recorder, "active");
    let base = start_server(state.clone()).await;
    post_notify(&base, Some("stop")).await;
    post_state_update(&base, "active").await;
    // Let the grace window those requests opened pass.
    let past = std::time::Instant::now()
        .checked_sub(botsignal::state_poller::HOOK_GRACE + Duration::from_secs(1))
        .unwrap();
    state
        .lock()
        .unwrap()
        .tracking
        .last_hook_at
        .insert(ID.to_string(), past);
    recorder.clear();
    readings.set(PANE, "waiting_for_user");
    tokio::task::spawn_blocking({
        let state = state.clone();
        move || poll_state_shared(&state)
    })
    .await
    .unwrap();
    assert_eq!(recorder.sends().len(), 1);
}

// ---------------------------------------------------------------------------
// /state-update into active (session-state)
// ---------------------------------------------------------------------------

// @spec SESS-042, NOTIF-034
#[tokio::test]
async fn a_state_update_into_active_reports_the_session_became_active() {
    let recorder = Recorder::default();
    let (state, _) = one_session(&recorder, "idle");
    let base = start_server(state).await;
    let start = Instant::now();
    post_state_update(&base, "active").await;
    let end = Instant::now();
    let times = recorder.dismissed_before();
    assert_eq!(times.len(), 1);
    assert!(start <= times[0] && times[0] <= end);
}

// @spec SESS-042
#[tokio::test]
async fn a_state_update_that_leaves_the_session_active_reports_nothing() {
    let recorder = Recorder::default();
    let (state, _) = one_session(&recorder, "active");
    let base = start_server(state).await;
    post_state_update(&base, "active").await;
    assert_eq!(recorder.calls(), vec![]);
}

// @spec SESS-042
#[tokio::test]
async fn a_state_update_into_another_state_reports_nothing() {
    let recorder = Recorder::default();
    let (state, _) = one_session(&recorder, "active");
    let base = start_server(state).await;
    post_state_update(&base, "idle").await;
    assert_eq!(recorder.calls(), vec![]);
}
