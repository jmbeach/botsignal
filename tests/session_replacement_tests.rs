//! `/session-add` replacing a session that `/resume` or `/clear` left behind on
//! the same tmux pane, the pin that follows the Claude running there, and what
//! a session keeps when it registers again under its own id.

mod common;

use std::io::Write;
use std::sync::{Arc, Condvar, Mutex};

use botsignal::models::{AppState, State, StateEvent};
use botsignal::pane::{Classification, PaneReading, UnreadableReason};
use serde_json::{Value, json};
use tokio::sync::broadcast::Receiver;

const PANE: &str = "%7";

struct Daemon {
    base: String,
    state: AppState,
}

impl Daemon {
    /// A daemon that sees exactly the given pids as running processes.
    async fn with_running(pids: &[u32]) -> Self {
        let mut state = State::with_platform(botsignal::platform::NoopPlatform);
        let pids = pids.to_vec();
        state.process_alive = Arc::new(move |pid| pids.contains(&pid));
        let state: AppState = Arc::new(Mutex::new(state));
        let app = botsignal::build_router(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { base, state }
    }

    async fn post(&self, path: &str, body: Value) {
        let status = reqwest::Client::new()
            .post(format!("{}{path}", self.base))
            .json(&body)
            .send()
            .await
            .unwrap()
            .status();
        assert_eq!(status, 200, "{path} {body}");
    }

    /// Register a session started as a new Claude.
    async fn add(&self, id: &str, pane: &str, pid: Option<u32>) {
        self.add_from(json!("startup"), id, pane, pid).await;
    }

    /// Register a session that continues in an existing process.
    async fn resume(&self, id: &str, pane: &str, pid: Option<u32>) {
        self.add_from(json!("resume"), id, pane, pid).await;
    }

    async fn add_from(&self, source: Value, id: &str, pane: &str, pid: Option<u32>) {
        let body = json!({"session_id": id, "tmux_pane": pane, "pid": pid, "source": source});
        self.post("/session-add", body).await;
    }

    async fn remove(&self, id: &str) {
        self.post("/session-remove", json!({"session_id": id}))
            .await;
    }

    async fn pin(&self, id: &str) {
        self.post("/pin", json!({"session_id": id, "pinned": true}))
            .await;
    }

    async fn status(&self) -> Value {
        reqwest::get(format!("{}/status", self.base))
            .await
            .unwrap()
            .json()
            .await
            .unwrap()
    }

    /// The listed session ids, sorted.
    async fn listed(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.status().await["claudes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["session_id"].as_str().unwrap().to_string())
            .collect();
        ids.sort();
        ids
    }

    async fn is_pinned(&self, id: &str) -> bool {
        self.status().await["claudes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["session_id"] == id)
            .unwrap_or_else(|| panic!("{id} is not listed"))["pinned"]
            .as_bool()
            .unwrap()
    }

    fn events(&self) -> Receiver<StateEvent> {
        self.state.lock().unwrap().broadcast_tx.subscribe()
    }

    fn owner(&self) -> Option<String> {
        let state = self.state.lock().unwrap();
        state.tracking.owner_of(PANE).map(str::to_string)
    }

    async fn wait_for_owner(&self, id: &str) {
        while self.owner().as_deref() != Some(id) {
            tokio::task::yield_now().await;
        }
    }
}

/// Session events received so far, as `+id` for added and `-id` for removed.
fn drain(events: &mut Receiver<StateEvent>) -> Vec<String> {
    std::iter::from_fn(|| events.try_recv().ok())
        .map(|event| match event {
            StateEvent::SessionAdded { session } => format!("+{}", session.session_id),
            StateEvent::SessionRemoved { session_id } => format!("-{session_id}"),
            other => panic!("unexpected event {other:?}"),
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Which sessions are replaced
// ---------------------------------------------------------------------------

// @spec REG-037
#[tokio::test]
async fn a_new_session_id_in_the_same_process_replaces_the_old_one() {
    for source in ["resume", "clear"] {
        let d = Daemon::with_running(&[100]).await;
        d.add("old", PANE, Some(100)).await;
        d.add_from(json!(source), "new", PANE, Some(100)).await;
        assert_eq!(d.listed().await, ["new"], "{source}");
        assert_eq!(d.owner().as_deref(), Some("new"), "{source}");
    }
}

// @spec REG-037
#[tokio::test]
async fn a_session_whose_process_has_exited_is_replaced() {
    let d = Daemon::with_running(&[200]).await;
    d.add("exited", PANE, Some(100)).await;
    d.add("known-pid", PANE, Some(200)).await;
    assert_eq!(d.listed().await, ["known-pid"]);

    // The old process is known to be gone even when the new one is unknown.
    let d = Daemon::with_running(&[]).await;
    d.add("exited", PANE, Some(100)).await;
    d.add("no-pid", PANE, None).await;
    assert_eq!(d.listed().await, ["no-pid"]);
}

// @spec REG-037
#[tokio::test]
async fn every_ended_session_on_the_pane_is_replaced() {
    let d = Daemon::with_running(&[100]).await;
    for (id, pid) in [("same-process", 100), ("exited", 300)] {
        let mut ended = common::session(id);
        ended.tmux_pane = Some(PANE.into());
        ended.pid = Some(pid);
        d.state.lock().unwrap().sessions.insert(id.into(), ended);
    }
    d.resume("new", PANE, Some(100)).await;
    assert_eq!(d.listed().await, ["new"]);
}

/// Pins pane ownership (SESS-028): a different, running process does not take
/// the pane, and its registration leaves the owner listed.
// @spec REG-037, REG-038
#[tokio::test]
async fn a_nested_session_does_not_replace_the_live_session_on_its_pane() {
    let d = Daemon::with_running(&[100, 200]).await;
    d.add("outer", PANE, Some(100)).await;
    d.add("nested", PANE, Some(200)).await;
    assert_eq!(d.owner().as_deref(), Some("outer"));
    assert_eq!(d.listed().await, ["nested", "outer"]);

    // The nested session's own id changes, though it never owned the pane.
    d.resume("nested-cleared", PANE, Some(200)).await;
    assert_eq!(d.owner().as_deref(), Some("outer"));
    assert_eq!(d.listed().await, ["nested-cleared", "outer"]);
}

// @spec REG-038
#[tokio::test]
async fn sessions_not_known_to_have_ended_are_kept() {
    for (old, new) in [(None, Some(100)), (Some(100), None), (None, None)] {
        let d = Daemon::with_running(&[100]).await;
        d.add("old", PANE, old).await;
        d.resume("new", PANE, new).await;
        assert_eq!(
            d.listed().await,
            ["new", "old"],
            "old pid {old:?}, new pid {new:?}"
        );
    }
}

/// Every `source` that does not say the session continues an earlier one.
fn other_sources() -> [Value; 5] {
    [
        json!("startup"),
        json!("compact"),
        json!("not-yet-invented"),
        json!(""),
        Value::Null,
    ]
}

// @spec REG-037, REG-038, REG-043
#[tokio::test]
async fn a_claude_sharing_the_pid_without_continuing_the_session_replaces_nothing() {
    for source in other_sources() {
        let d = Daemon::with_running(&[100]).await;
        d.add("outer", PANE, Some(100)).await;
        d.pin("outer").await;
        d.add_from(source.clone(), "nested", PANE, Some(100)).await;
        assert_eq!(d.listed().await, ["nested", "outer"], "source {source}");
        assert!(d.is_pinned("outer").await, "source {source}");
        assert!(!d.is_pinned("nested").await, "source {source}");
    }
}

// @spec REG-037, REG-038
#[tokio::test]
async fn a_registration_without_the_source_field_replaces_nothing() {
    let d = Daemon::with_running(&[100]).await;
    d.add("outer", PANE, Some(100)).await;
    let body = json!({"session_id": "nested", "tmux_pane": PANE, "pid": 100});
    d.post("/session-add", body).await;
    assert_eq!(d.listed().await, ["nested", "outer"]);
}

// @spec REG-048
#[tokio::test]
async fn the_source_appears_in_no_response_or_event() {
    let d = Daemon::with_running(&[100]).await;
    let mut events = d.events();
    d.add_from(json!("distinctive-source"), "s", PANE, Some(100))
        .await;
    let status = d.status().await;
    assert_eq!(status["claudes"][0]["session_id"], "s");
    assert!(!status.to_string().contains("distinctive-source"));
    let StateEvent::SessionAdded { session } = events.recv().await.unwrap() else {
        panic!("expected the registration's event");
    };
    let sent = serde_json::to_string(&session).unwrap();
    assert!(!sent.contains("distinctive-source"), "{sent}");
}

// @spec REG-037
#[tokio::test]
async fn sessions_on_other_panes_or_without_one_are_kept() {
    let d = Daemon::with_running(&[100]).await;
    d.add("other-pane", "%8", Some(100)).await;
    let mut no_pane = common::session_add_request("no-pane");
    no_pane.pid = Some(100);
    let mut no_pane = serde_json::to_value(no_pane).unwrap();
    no_pane["source"] = json!("resume");
    d.post("/session-add", no_pane.clone()).await;
    d.resume("new", PANE, Some(100)).await;
    // A session with no pane replaces nothing either.
    d.post("/session-add", no_pane).await;
    assert_eq!(d.listed().await, ["new", "no-pane", "other-pane"]);
}

// ---------------------------------------------------------------------------
// What a replacement does
// ---------------------------------------------------------------------------

// @spec REG-039
#[tokio::test]
async fn replacing_a_session_forgets_everything_held_for_it() {
    let d = Daemon::with_running(&[100]).await;
    d.add("old", PANE, Some(100)).await;
    {
        let mut state = d.state.lock().unwrap();
        state.stale_candidates.insert("old".into());
        state.stale_candidates.insert("unrelated".into());
        state.tracking.record_hook("old");
    }
    d.resume("new", PANE, Some(100)).await;

    let state = d.state.lock().unwrap();
    assert!(!state.stale_candidates.contains("old"));
    assert!(state.stale_candidates.contains("unrelated"));
    assert!(!state.tracking.last_hook_at.contains_key("old"));
    assert!(!state.tracking.last_write.contains_key("old"));
}

// @spec REG-040, STREAM-029
#[tokio::test(flavor = "multi_thread")]
async fn clients_hear_of_the_removal_then_the_new_session() {
    let d = Daemon::with_running(&[100]).await;
    d.add("old", PANE, Some(100)).await;
    let mut events = d.events();
    d.resume("new", PANE, Some(100)).await;
    assert_eq!(drain(&mut events), ["-old", "+new"]);
}

/// Every event is sent under the lock that made the change, so a client woken by
/// the removal can never read a list that still has the old session or lacks the
/// new one.
// @spec REG-037, REG-040, STREAM-029, STREAM-031
#[tokio::test(flavor = "multi_thread")]
async fn whoever_hears_of_the_removal_already_finds_the_new_session() {
    let d = Daemon::with_running(&[100]).await;
    d.add("old", PANE, Some(100)).await;
    let mut events = d.events();
    let state = d.state.clone();
    let listener = tokio::spawn(async move {
        let first = events.recv().await.unwrap();
        let mut listed: Vec<String> = state.lock().unwrap().sessions.keys().cloned().collect();
        listed.sort();
        (matches!(first, StateEvent::SessionRemoved { .. }), listed)
    });
    d.resume("new", PANE, Some(100)).await;
    let (removal_came_first, listed) = listener.await.unwrap();
    assert!(removal_came_first);
    assert_eq!(listed, ["new"]);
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

// The server runs on this test's thread, so the thread's subscriber sees it.
// @spec REG-041
#[tokio::test(flavor = "current_thread")]
async fn a_replacement_is_logged_with_both_sessions_and_the_pane() {
    let buffer = Arc::new(Mutex::new(Vec::new()));
    let writer = buffer.clone();
    let _logging = tracing::subscriber::set_default(
        tracing_subscriber::fmt()
            .with_writer(move || LogCapture(writer.clone()))
            .with_max_level(tracing::Level::INFO)
            .with_ansi(false)
            .finish(),
    );
    let d = Daemon::with_running(&[100]).await;
    d.add("old-session", PANE, Some(100)).await;
    d.resume("new-session", PANE, Some(100)).await;

    let log = String::from_utf8(buffer.lock().unwrap().clone()).unwrap();
    let matching = log
        .lines()
        .filter(|line| {
            ["INFO", "old-session", "new-session", PANE]
                .iter()
                .all(|part| line.contains(part))
        })
        .count();
    assert_eq!(matching, 1, "{log}");
}

// ---------------------------------------------------------------------------
// Overlapping registrations
// ---------------------------------------------------------------------------

/// Holds each pane reading until the test releases it; readings are numbered
/// from 0 in the order they start.
#[derive(Clone, Default)]
struct Gate(Arc<(Mutex<GateState>, Condvar)>);

#[derive(Default)]
struct GateState {
    started: usize,
    released: Vec<usize>,
    /// The state each reading reports; one past the end is unreadable.
    shows: Vec<&'static str>,
}

impl Gate {
    fn install(&self, d: &Daemon) {
        let gate = self.0.clone();
        d.state.lock().unwrap().pane_reader = Arc::new(move |_pane: &str| {
            let (state, changed) = &*gate;
            let mut state = state.lock().unwrap();
            let reading = state.started;
            state.started += 1;
            let state = changed
                .wait_while(state, |s| !s.released.contains(&reading))
                .unwrap();
            match state.shows.get(reading) {
                Some(shown) => PaneReading::Readable(Classification {
                    state: Some(*shown),
                    permission_mode: None,
                    branch: None,
                }),
                None => PaneReading::Unreadable(UnreadableReason::CaptureFailed),
            }
        });
    }

    fn release(&self, reading: usize) {
        let (state, changed) = &*self.0;
        state.lock().unwrap().released.push(reading);
        changed.notify_all();
    }

    async fn wait_for_readings(&self, count: usize) {
        while self.0.0.lock().unwrap().started < count {
            tokio::task::yield_now().await;
        }
    }
}

// @spec REG-042, REG-005, REG-036
#[tokio::test(flavor = "multi_thread")]
async fn a_registration_overtaken_by_its_successor_is_not_stored() {
    let d = Daemon::with_running(&[100]).await;
    let gate = Gate::default();
    gate.install(&d);
    let mut events = d.events();

    let old = async {
        d.add("old", PANE, Some(100)).await;
    };
    let new = async {
        d.wait_for_owner("old").await;
        gate.wait_for_readings(1).await;
        gate.release(1);
        d.resume("new", PANE, Some(100)).await;
        gate.release(0);
    };
    tokio::join!(old, new);

    assert_eq!(d.listed().await, ["new"]);
    assert_eq!(drain(&mut events), ["+new"]);
}

/// The pair shares a pane that a live outer session owns, so neither ever owns
/// it. A session that does not own its pane takes no pane reading, so the older
/// registration is held on its transcript instead: a pipe, which opens and
/// reads only as far as the test lets it.
// @spec REG-037, REG-042
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_overtaken_nested_registration_is_not_stored() {
    let d = Daemon::with_running(&[100, 200]).await;
    d.add("outer", PANE, Some(100)).await;

    let dir = tempfile::tempdir().unwrap();
    let transcript = dir.path().join("transcript.jsonl");
    let path = std::ffi::CString::new(transcript.to_str().unwrap()).unwrap();
    // SAFETY: `path` is a valid C string for the length of the call.
    assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);

    let mut old = common::session_add_request("nested-old");
    old.tmux_pane = Some(PANE.into());
    old.pid = Some(200);
    old.transcript_path = Some(transcript.to_string_lossy().into_owned());
    let old = async {
        d.post("/session-add", serde_json::to_value(old).unwrap())
            .await;
    };
    let new = async {
        // Opening the writing end waits until the older registration reads.
        let path = transcript.clone();
        let writer =
            tokio::task::spawn_blocking(move || std::fs::File::options().write(true).open(path))
                .await
                .unwrap()
                .unwrap();
        d.resume("nested-new", PANE, Some(200)).await;
        std::fs::remove_file(&transcript).unwrap();
        drop(writer);
    };
    tokio::join!(old, new);

    assert_eq!(d.owner().as_deref(), Some("outer"));
    assert_eq!(d.listed().await, ["nested-new", "outer"]);
}

// @spec REG-042, REG-006, SESS-048
#[tokio::test(flavor = "multi_thread")]
async fn an_overtaken_registration_leaves_its_earlier_record_alone() {
    let d = Daemon::with_running(&[100]).await;
    d.add("old", "%9", Some(100)).await;
    let gate = Gate::default();
    gate.install(&d);

    let old = async {
        d.add("old", PANE, Some(100)).await;
    };
    let new = async {
        d.wait_for_owner("old").await;
        gate.wait_for_readings(1).await;
        gate.release(1);
        d.resume("new", PANE, Some(100)).await;
        gate.release(0);
    };
    tokio::join!(old, new);

    assert_eq!(d.listed().await, ["new", "old"]);
    let state = d.state.lock().unwrap();
    assert_eq!(state.sessions["old"].tmux_pane.as_deref(), Some("%9"));
    assert_eq!(state.tracking.owner_of("%9"), Some("old"));
}

/// The outer session is slow to register and a Claude it started directly, with
/// the same pid, is stored first. Whichever way the outer one started, neither
/// has ended.
// @spec REG-037, REG-038, REG-042
#[tokio::test(flavor = "multi_thread")]
async fn a_nested_claude_with_the_same_pid_does_not_overtake_the_outer_session() {
    for outer_source in ["startup", "clear"] {
        let d = Daemon::with_running(&[100]).await;
        let gate = Gate::default();
        gate.install(&d);

        let outer = async {
            d.add_from(json!(outer_source), "outer", PANE, Some(100))
                .await;
        };
        let nested = async {
            d.wait_for_owner("outer").await;
            gate.wait_for_readings(1).await;
            gate.release(1);
            d.add("nested", PANE, Some(100)).await;
            gate.release(0);
        };
        tokio::join!(outer, nested);

        assert_eq!(d.listed().await, ["nested", "outer"], "{outer_source}");
    }
}

// @spec REG-037, REG-042
#[tokio::test(flavor = "multi_thread")]
async fn a_successor_still_registering_replaces_the_old_session_when_stored() {
    let d = Daemon::with_running(&[100]).await;
    let gate = Gate::default();
    gate.install(&d);
    let mut events = d.events();

    let old = async {
        d.add("old", PANE, Some(100)).await;
        gate.release(1);
    };
    let new = async {
        gate.wait_for_readings(1).await;
        let register = d.resume("new", PANE, Some(100));
        let release_old = async {
            // The successor has claimed the pane and waits on its reading.
            gate.wait_for_readings(2).await;
            gate.release(0);
        };
        tokio::join!(register, release_old);
    };
    tokio::join!(old, new);

    assert_eq!(d.listed().await, ["new"]);
    assert_eq!(drain(&mut events), ["+old", "-old", "+new"]);
}

// ---------------------------------------------------------------------------
// Pins
// ---------------------------------------------------------------------------

// @spec REG-043, REG-011
#[tokio::test]
async fn a_pin_follows_a_session_whose_end_hook_was_cancelled() {
    let d = Daemon::with_running(&[100]).await;
    d.add("old", PANE, Some(100)).await;
    d.pin("old").await;
    d.resume("new", PANE, Some(100)).await;
    assert!(d.is_pinned("new").await);
    assert_eq!(d.listed().await, ["new"]);
}

// @spec REG-044, REG-045
#[tokio::test]
async fn a_pin_follows_a_session_whose_end_hook_arrived() {
    let d = Daemon::with_running(&[100]).await;
    d.add("old", PANE, Some(100)).await;
    d.pin("old").await;
    d.remove("old").await;
    d.resume("new", PANE, Some(100)).await;
    assert!(d.is_pinned("new").await);
}

// @spec REG-044
#[tokio::test]
async fn a_held_pin_waits_for_a_session_that_continues_the_pinned_one() {
    for source in other_sources() {
        let d = Daemon::with_running(&[100]).await;
        d.add("old", PANE, Some(100)).await;
        d.pin("old").await;
        d.remove("old").await;
        d.add_from(source.clone(), "nested", PANE, Some(100)).await;
        assert!(!d.is_pinned("nested").await, "source {source}");
        d.add_from(json!("clear"), "new", PANE, Some(100)).await;
        assert!(d.is_pinned("new").await, "source {source}");
    }
}

// @spec REG-044
#[tokio::test]
async fn a_held_pin_is_used_once() {
    let d = Daemon::with_running(&[100]).await;
    d.add("first", PANE, Some(100)).await;
    d.pin("first").await;
    d.remove("first").await;
    d.resume("second", PANE, Some(100)).await;
    assert!(d.is_pinned("second").await);
    d.post("/pin", json!({"session_id": "second", "pinned": false}))
        .await;
    d.remove("second").await;
    d.resume("third", PANE, Some(100)).await;
    assert!(!d.is_pinned("third").await);
}

// @spec REG-011, REG-043, REG-045
#[tokio::test]
async fn an_unpinned_session_passes_on_no_pin() {
    let d = Daemon::with_running(&[100]).await;
    d.add("first", PANE, Some(100)).await;
    d.resume("second", PANE, Some(100)).await;
    assert!(!d.is_pinned("second").await);
    d.remove("second").await;
    d.resume("third", PANE, Some(100)).await;
    assert!(!d.is_pinned("third").await);
}

// @spec REG-043, REG-044, REG-045
#[tokio::test]
async fn a_pin_does_not_pass_to_another_process_pane_or_unknown_pid() {
    for remove_first in [true, false] {
        for (pane, pid) in [(PANE, Some(200)), ("%8", Some(100)), (PANE, None)] {
            let d = Daemon::with_running(&[200]).await;
            d.add("old", PANE, Some(100)).await;
            d.pin("old").await;
            if remove_first {
                d.remove("old").await;
            }
            d.resume("new", pane, pid).await;
            assert!(
                !d.is_pinned("new").await,
                "removed first: {remove_first}, new session on {pane} with pid {pid:?}"
            );
        }
    }
}

// @spec REG-045
#[tokio::test]
async fn a_pinned_session_with_an_unknown_pid_leaves_no_pin() {
    let d = Daemon::with_running(&[100]).await;
    d.add("old", PANE, None).await;
    d.pin("old").await;
    d.remove("old").await;
    d.add("unknown", PANE, None).await;
    assert!(!d.is_pinned("unknown").await);
    d.add("known", PANE, Some(100)).await;
    assert!(!d.is_pinned("known").await);
}

/// Leaves a pin held for pid 100, registers `between`, then returns whether a
/// session of pid 100 still finds the pin.
async fn pin_survives(between: Option<u32>, between_pane: &str) -> bool {
    let d = Daemon::with_running(&[]).await;
    d.add("old", PANE, Some(100)).await;
    d.pin("old").await;
    d.remove("old").await;
    d.add("between", between_pane, between).await;
    d.resume("new", PANE, Some(100)).await;
    d.is_pinned("new").await
}

// @spec REG-046
#[tokio::test]
async fn another_claude_taking_the_pane_discards_the_held_pin() {
    assert!(!pin_survives(Some(200), PANE).await);
}

// @spec REG-046
#[tokio::test]
async fn a_held_pin_outlasts_unknown_pids_and_other_panes() {
    assert!(pin_survives(None, PANE).await, "unknown pid");
    assert!(pin_survives(Some(200), "%8").await, "another pane");
}

// @spec REG-046
#[tokio::test]
async fn a_session_that_does_not_own_the_pane_leaves_held_pins_alone() {
    let d = Daemon::with_running(&[100, 200]).await;
    d.add("old", PANE, Some(100)).await;
    d.pin("old").await;
    d.remove("old").await;
    // Put an unpinned owner in place directly: registering it would use up
    // the held pin this test is about.
    let mut owner = common::session("owner");
    owner.tmux_pane = Some(PANE.into());
    owner.pid = Some(100);
    {
        let mut state = d.state.lock().unwrap();
        state.sessions.insert("owner".into(), owner);
        state.tracking.claim_pane(PANE, "owner");
    }
    d.add("nested", PANE, Some(200)).await;
    d.resume("new", PANE, Some(100)).await;
    assert!(d.is_pinned("new").await);
}

// @spec REG-047
#[tokio::test]
async fn a_held_pin_appears_in_no_response_or_event() {
    let d = Daemon::with_running(&[100]).await;
    d.add("old", PANE, Some(100)).await;
    d.pin("old").await;
    let mut events = d.events();
    d.remove("old").await;
    assert_eq!(d.status().await, json!({"claudes": []}));
    assert_eq!(drain(&mut events), ["-old"]);
}

// ---------------------------------------------------------------------------
// Registering a session again
// ---------------------------------------------------------------------------

/// A transcript of user messages, from which registration infers `active`.
struct Transcript(tempfile::TempDir);

impl Transcript {
    /// A path at which no file exists yet.
    fn unwritten() -> Self {
        Self(tempfile::tempdir().unwrap())
    }

    fn with_entry(uuid: &str) -> Self {
        let transcript = Self::unwritten();
        transcript.append(uuid);
        transcript
    }

    fn path(&self) -> String {
        let path = self.0.path().join("transcript.jsonl");
        path.to_string_lossy().into_owned()
    }

    fn append(&self, uuid: &str) {
        let entry = json!({"type": "user", "uuid": uuid, "message": {"content": "hi"}});
        let mut file = std::fs::File::options()
            .create(true)
            .append(true)
            .open(self.path())
            .unwrap();
        writeln!(file, "{entry}").unwrap();
    }
}

impl Daemon {
    async fn add_with_transcript(&self, id: &str, source: &str, transcript: &Transcript) {
        let body = json!({
            "session_id": id,
            "tmux_pane": PANE,
            "pid": 100,
            "source": source,
            "transcript_path": transcript.path(),
        });
        self.post("/session-add", body).await;
    }

    async fn set_state(&self, id: &str, state: &str) {
        self.post("/state-update", json!({"session_id": id, "state": state}))
            .await;
    }

    /// Register `s`, then move it to `idle`, which leaves it the anchors
    /// `u1` and `u2`.
    async fn with_shifted_anchors(&self) -> Transcript {
        let transcript = Transcript::with_entry("u1");
        self.add_with_transcript("s", "startup", &transcript).await;
        transcript.append("u2");
        self.set_state("s", "idle").await;
        assert_eq!(self.anchors("s"), anchors("u1", "u2"));
        transcript
    }

    /// The session's (previous, last) state-change anchors.
    fn anchors(&self, id: &str) -> (Option<String>, Option<String>) {
        let state = self.state.lock().unwrap();
        let session = &state.sessions[id];
        (
            session.prev_state_change_message_uuid.clone(),
            session.last_state_change_message_uuid.clone(),
        )
    }

    fn current_state(&self, id: &str) -> Option<String> {
        self.state.lock().unwrap().sessions[id]
            .current_state
            .clone()
    }
}

fn anchors(prev: &str, last: &str) -> (Option<String>, Option<String>) {
    (Some(prev.into()), Some(last.into()))
}

// @spec REG-028, REG-011, REG-012
#[tokio::test]
async fn a_session_registering_again_stays_pinned() {
    for source in ["startup", "resume", "clear", "compact"] {
        for (pane, pid) in [(PANE, Some(100)), ("%8", Some(200)), (PANE, None)] {
            let case = format!("{source} on {pane} with pid {pid:?}");
            let d = Daemon::with_running(&[100, 200]).await;
            d.add("s", PANE, Some(100)).await;
            d.pin("s").await;
            let mut events = d.events();
            d.add_from(json!(source), "s", pane, pid).await;
            assert!(d.is_pinned("s").await, "{case}");
            let StateEvent::SessionAdded { session } = events.recv().await.unwrap() else {
                panic!("expected the registration's event: {case}");
            };
            assert!(session.pinned, "event: {case}");
        }
    }
}

// @spec REG-028
#[tokio::test]
async fn a_session_without_a_pane_registering_again_stays_pinned() {
    let d = Daemon::with_running(&[]).await;
    d.post("/session-add", json!({"session_id": "s"})).await;
    d.pin("s").await;
    d.post("/session-add", json!({"session_id": "s"})).await;
    assert!(d.is_pinned("s").await);
}

// @spec REG-011
#[tokio::test]
async fn an_unpinned_session_registering_again_stays_unpinned() {
    let d = Daemon::with_running(&[100]).await;
    d.add("s", PANE, Some(100)).await;
    d.add_from(json!("compact"), "s", PANE, Some(100)).await;
    assert!(!d.is_pinned("s").await);
}

/// `/resume` from a pinned session to one that is still listed: the Claude in
/// the pane is the pinned one, whatever the resumed session's own record says.
// @spec REG-043, REG-028
#[tokio::test]
async fn an_unpinned_session_registering_again_can_take_over_a_pin() {
    let d = Daemon::with_running(&[100]).await;
    d.add("listed", "%8", Some(100)).await;
    d.add("pinned", PANE, Some(100)).await;
    d.pin("pinned").await;
    d.resume("listed", PANE, Some(100)).await;
    assert!(d.is_pinned("listed").await);
    assert_eq!(d.listed().await, ["listed"]);
}

/// Pins session-state's anchor rule (SESS-001): real transitions set the
/// anchors, and registering again leaves them alone though the state differs.
/// The hook just before the registration does not hold the state (SESS-049).
// @spec REG-028, SESS-001, SESS-003, SESS-049
#[tokio::test]
async fn a_session_registering_again_keeps_the_anchors_its_state_changes_left() {
    for source in ["startup", "resume", "clear", "compact"] {
        let d = Daemon::with_running(&[100]).await;
        let transcript = d.with_shifted_anchors().await;
        transcript.append("u3");
        d.add_with_transcript("s", source, &transcript).await;
        assert_eq!(d.current_state("s").as_deref(), Some("active"), "{source}");
        assert_eq!(d.anchors("s"), anchors("u1", "u2"), "{source}");

        // The next transition shifts from the kept anchor.
        d.set_state("s", "idle").await;
        assert_eq!(d.anchors("s"), anchors("u2", "u3"), "{source}");
    }
}

// @spec REG-028, SESS-001
#[tokio::test]
async fn a_different_transcript_path_does_not_change_the_anchors() {
    let d = Daemon::with_running(&[100]).await;
    let _first = d.with_shifted_anchors().await;
    let moved = Transcript::with_entry("other");
    d.add_with_transcript("s", "resume", &moved).await;
    assert_eq!(d.anchors("s"), anchors("u1", "u2"));

    let without_transcript = json!({"session_id": "s"});
    d.post("/session-add", without_transcript).await;
    assert_eq!(d.anchors("s"), anchors("u1", "u2"));
}

// @spec REG-028, SESS-001
#[tokio::test]
async fn null_anchors_stay_null_when_a_session_registers_again() {
    let d = Daemon::with_running(&[100]).await;
    let transcript = Transcript::unwritten();
    d.add_with_transcript("s", "startup", &transcript).await;
    assert_eq!(d.anchors("s"), (None, None));
    transcript.append("u1");
    d.add_with_transcript("s", "compact", &transcript).await;
    assert_eq!(d.anchors("s"), (None, None));
}

// @spec SESS-001
#[tokio::test]
async fn a_new_session_id_does_not_take_the_old_ones_anchors() {
    let d = Daemon::with_running(&[100]).await;
    let _old = d.with_shifted_anchors().await;
    let transcript = Transcript::with_entry("new-entry");
    d.add_with_transcript("new", "clear", &transcript).await;
    assert_eq!(d.listed().await, ["new"]);
    assert_eq!(d.anchors("new"), (None, Some("new-entry".into())));
}

// @spec REG-006
#[tokio::test]
async fn registering_again_clears_what_the_request_omits() {
    let d = Daemon::with_running(&[100]).await;
    let first = json!({
        "session_id": "s",
        "transcript_path": "/nowhere/t.jsonl",
        "cwd": "/nowhere",
        "permission_mode": "plan",
        "tmux_pane": PANE,
        "terminal_app": "tmux",
        "pid": 100,
    });
    d.post("/session-add", first).await;
    d.post("/session-add", json!({"session_id": "s"})).await;
    let status = d.status().await;
    for field in [
        "transcript_path",
        "cwd",
        "permission_mode",
        "tmux_pane",
        "terminal_app",
        "pid",
    ] {
        assert_eq!(status["claudes"][0][field], Value::Null, "{field}");
    }
}

/// Registers `s` again and runs `meanwhile` while that registration waits on
/// its pane reading.
async fn during_registration(
    d: &Daemon,
    transcript: &Transcript,
    meanwhile: impl Future<Output = ()>,
) {
    let gate = Gate::default();
    gate.install(d);
    let register = d.add_with_transcript("s", "compact", transcript);
    let interrupt = async {
        gate.wait_for_readings(1).await;
        meanwhile.await;
        gate.release(0);
    };
    tokio::join!(register, interrupt);
}

// @spec REG-028
#[tokio::test(flavor = "multi_thread")]
async fn a_pin_changed_while_the_session_registers_again_is_kept() {
    for pinned in [true, false] {
        let d = Daemon::with_running(&[100]).await;
        let transcript = d.with_shifted_anchors().await;
        let set_pin = |pinned: bool| d.post("/pin", json!({"session_id": "s", "pinned": pinned}));
        set_pin(!pinned).await;
        during_registration(&d, &transcript, set_pin(pinned)).await;
        assert_eq!(d.is_pinned("s").await, pinned);
    }
}

// @spec REG-028
#[tokio::test(flavor = "multi_thread")]
async fn anchors_shifted_while_the_session_registers_again_are_kept() {
    let d = Daemon::with_running(&[100]).await;
    let transcript = d.with_shifted_anchors().await;
    transcript.append("u3");
    during_registration(&d, &transcript, d.set_state("s", "waiting_for_user")).await;
    assert_eq!(d.anchors("s"), anchors("u2", "u3"));
}

impl Daemon {
    async fn notify(&self, id: &str, notification_type: &str) {
        let body = json!({
            "session_id": id,
            "title": "t",
            "message": "m",
            "notification_type": notification_type,
            "tmux_pane": PANE,
        });
        self.post("/notify", body).await;
    }
}

/// Pins session-state's rule (SESS-049) for the record this segment rebuilds.
/// The registration itself reads `active` from the transcript.
// @spec SESS-049, REG-006
#[tokio::test(flavor = "multi_thread")]
async fn a_hook_handled_while_the_session_registers_again_keeps_its_state() {
    // `idle` repeats the state the session already has.
    for (path, value, kept) in [
        ("/state-update", "waiting_for_user", "waiting_for_user"),
        ("/state-update", "idle", "idle"),
        ("/notify", "permission_prompt", "waiting_for_permission"),
        ("/notify", "stop", "idle"),
    ] {
        let case = format!("{path} {value}");
        let d = Daemon::with_running(&[100]).await;
        let transcript = d.with_shifted_anchors().await;
        let mut events = d.events();
        let hook = async {
            if path == "/notify" {
                d.notify("s", value).await;
            } else {
                d.set_state("s", value).await;
            }
        };
        during_registration(&d, &transcript, hook).await;
        assert_eq!(d.current_state("s").as_deref(), Some(kept), "{case}");

        let announced = std::iter::from_fn(|| events.try_recv().ok()).find_map(|e| match e {
            StateEvent::SessionAdded { session } => session.current_state,
            _ => None,
        });
        assert_eq!(announced.as_deref(), Some(kept), "event: {case}");
    }
}

/// The poller agrees with the kept state, so it has nothing to correct.
// @spec SESS-049, SESS-001
#[tokio::test(flavor = "multi_thread")]
async fn a_hook_handled_during_registration_shifts_the_anchors_once() {
    let d = Daemon::with_running(&[100]).await;
    let transcript = d.with_shifted_anchors().await;
    transcript.append("u3");
    during_registration(&d, &transcript, d.set_state("s", "waiting_for_user")).await;
    transcript.append("u4");

    {
        let mut state = d.state.lock().unwrap();
        // As if the hook's grace window had passed.
        state.tracking.last_hook_at.clear();
        state.pane_reader = Arc::new(|_| {
            PaneReading::Readable(Classification {
                state: Some("waiting_for_user"),
                permission_mode: None,
                branch: None,
            })
        });
    }
    let polled = d.state.clone();
    tokio::task::spawn_blocking(move || botsignal::state_poller::poll_state_shared(&polled))
        .await
        .unwrap();
    assert_eq!(d.current_state("s").as_deref(), Some("waiting_for_user"));
    assert_eq!(d.anchors("s"), anchors("u2", "u3"));
}

/// `/notify` arrives first but is held in its tmux lookup, so it writes the
/// state only after the registration has arrived.
// @spec SESS-049
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_hook_that_arrived_first_counts_by_when_its_state_was_written() {
    let d = Daemon::with_running(&[100]).await;
    let transcript = d.with_shifted_anchors().await;
    let (started, mut lookup_started) = tokio::sync::mpsc::unbounded_channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let released = Mutex::new(released);
    d.state.lock().unwrap().tmux_resolver = Arc::new(move |_| {
        started.send(()).unwrap();
        // The handler calls this on an async worker: let another worker take
        // over the requests queued there, or the registration may never run.
        tokio::task::block_in_place(|| released.lock().unwrap().recv().unwrap());
        None
    });

    let (written, notify_done) = tokio::sync::oneshot::channel();
    let notify = async {
        d.notify("s", "permission_prompt").await;
        written.send(()).unwrap();
    };
    let register = async {
        lookup_started.recv().await.unwrap();
        during_registration(&d, &transcript, async {
            release.send(()).unwrap();
            notify_done.await.unwrap();
        })
        .await;
    };
    tokio::join!(notify, register);
    assert_eq!(
        d.current_state("s").as_deref(),
        Some("waiting_for_permission")
    );
}

/// Both registrations arrive before the hook, and each keeps its state.
// @spec SESS-049
#[tokio::test(flavor = "multi_thread")]
async fn a_hook_counts_for_every_registration_it_was_handled_during() {
    let d = Daemon::with_running(&[100]).await;
    let transcript = d.with_shifted_anchors().await;
    let gate = Gate::default();
    gate.install(&d);
    let (first_saved, saved) = tokio::sync::oneshot::channel();
    let first = async {
        d.add_with_transcript("s", "compact", &transcript).await;
        first_saved.send(()).unwrap();
    };
    let second = async {
        gate.wait_for_readings(1).await;
        d.add_with_transcript("s", "compact", &transcript).await;
    };
    let hook = async {
        gate.wait_for_readings(2).await;
        d.set_state("s", "waiting_for_user").await;
        gate.release(0);
        saved.await.unwrap();
        gate.release(1);
    };
    tokio::join!(first, second, hook);
    assert_eq!(d.current_state("s").as_deref(), Some("waiting_for_user"));
}

// @spec SESS-049, SESS-003
#[tokio::test(flavor = "multi_thread")]
async fn a_hook_does_not_outlast_the_removal_of_its_session() {
    let d = Daemon::with_running(&[100]).await;
    let transcript = d.with_shifted_anchors().await;
    during_registration(&d, &transcript, async {
        d.set_state("s", "waiting_for_user").await;
        d.remove("s").await;
    })
    .await;
    assert_eq!(d.current_state("s").as_deref(), Some("active"));
}

// @spec REG-028, REG-011, SESS-001
#[tokio::test(flavor = "multi_thread")]
async fn a_session_removed_while_it_registers_again_is_stored_as_new() {
    let d = Daemon::with_running(&[100]).await;
    let transcript = d.with_shifted_anchors().await;
    d.pin("s").await;
    during_registration(&d, &transcript, d.remove("s")).await;
    assert!(!d.is_pinned("s").await);
    assert_eq!(d.anchors("s"), (None, Some("u2".into())));
}

// @spec REG-042
#[tokio::test(flavor = "multi_thread")]
async fn an_overtaken_registration_leaves_its_records_pin_and_anchors_alone() {
    let d = Daemon::with_running(&[100]).await;
    let mut record = common::session("s");
    record.tmux_pane = Some("%9".into());
    record.pinned = true;
    record.prev_state_change_message_uuid = Some("u1".into());
    record.last_state_change_message_uuid = Some("u2".into());
    d.state.lock().unwrap().sessions.insert("s".into(), record);

    let transcript = Transcript::with_entry("u3");
    let gate = Gate::default();
    gate.install(&d);
    gate.release(1);
    let overtaken = d.add_with_transcript("s", "compact", &transcript);
    let newer = async {
        gate.wait_for_readings(1).await;
        d.resume("newer", PANE, Some(100)).await;
        gate.release(0);
    };
    tokio::join!(overtaken, newer);

    assert_eq!(d.listed().await, ["newer", "s"]);
    assert!(d.is_pinned("s").await);
    assert!(!d.is_pinned("newer").await);
    assert_eq!(d.anchors("s"), anchors("u1", "u2"));
}

/// The registration arrives before the poller's snapshot but writes the record
/// after it, so the poller's reading must not shift the anchors it kept.
// @spec SESS-038, REG-028
#[tokio::test(flavor = "multi_thread")]
async fn a_poll_begun_during_registration_does_not_shift_the_kept_anchors() {
    let d = Daemon::with_running(&[100]).await;
    let transcript = d.with_shifted_anchors().await;
    // Not a hook's doing, so that no grace window holds the poller back.
    d.state.lock().unwrap().tracking.last_hook_at.clear();
    transcript.append("u3");

    let gate = Gate::default();
    gate.0.0.lock().unwrap().shows = vec!["active", "waiting_for_user"];
    gate.install(&d);
    let polled = d.state.clone();
    let mut poll = None;
    let start_poll = async {
        gate.wait_for_readings(1).await;
        poll = Some(tokio::task::spawn_blocking(move || {
            botsignal::state_poller::poll_state_shared(&polled);
        }));
        gate.wait_for_readings(2).await;
        gate.release(0);
    };
    let register = d.add_with_transcript("s", "compact", &transcript);
    tokio::join!(start_poll, register);
    gate.release(1);
    poll.unwrap().await.unwrap();

    assert_eq!(d.current_state("s").as_deref(), Some("active"));
    assert_eq!(d.anchors("s"), anchors("u1", "u2"));
}
