//! Dismissing a session's pending notification when the registry removes the
//! session, by `/session-remove`, a reaper sweep, or a new session replacing it
//! on its pane. The platform is a recording double whose dismissals can be held
//! open, to show that a removal does not wait for its dismissal.

mod common;

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use botsignal::models::{AppState, State};
use botsignal::notify;
use botsignal::platform::Platform;
use botsignal::reaper::run_sweep;
use serde_json::{Value, json};

const PANE: &str = "%7";
const WAIT: Duration = Duration::from_secs(5);
/// How long a request may take before it counts as waiting on a held dismissal,
/// which is held indefinitely; generous, since a client's first request is slow.
const RESPONSE: Duration = Duration::from_secs(30);
/// How long to watch for a dismissal that should never come.
const QUIET: Duration = Duration::from_millis(300);

// ---------------------------------------------------------------------------
// Recording platform
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Call {
    Send { session: String },
    Suppress,
    HasPending,
    Dismiss { session: String },
    DismissBefore { session: String, before: Instant },
}

#[derive(Default)]
struct Log {
    calls: Vec<Call>,
    /// While set, a dismissal records itself and then waits until cleared.
    hold: bool,
}

#[derive(Clone, Default)]
struct Recorder(Arc<(Mutex<Log>, Condvar)>);

impl Recorder {
    fn push(&self, call: Call) {
        let (log, cv) = &*self.0;
        log.lock().unwrap().calls.push(call);
        cv.notify_all();
    }

    /// Record a dismissal, then wait while dismissals are held.
    fn dismissal(&self, call: Call) {
        self.push(call);
        let (log, cv) = &*self.0;
        let guard = log.lock().unwrap();
        let _released = cv.wait_while(guard, |l| l.hold).unwrap();
    }

    fn calls(&self) -> Vec<Call> {
        self.0.0.lock().unwrap().calls.clone()
    }

    fn hold(&self, on: bool) {
        let (log, cv) = &*self.0;
        log.lock().unwrap().hold = on;
        cv.notify_all();
    }

    /// The sessions passed to `dismiss_notification_sent_before`, with times.
    fn dismissed_before(&self) -> Vec<(String, Instant)> {
        self.calls()
            .into_iter()
            .filter_map(|c| match c {
                Call::DismissBefore { session, before } => Some((session, before)),
                _ => None,
            })
            .collect()
    }

    /// Wait until some call satisfies `pred`, or panic after `WAIT`.
    fn wait_for(&self, pred: impl Fn(&Call) -> bool) {
        let (log, cv) = &*self.0;
        let guard = log.lock().unwrap();
        let (guard, timeout) = cv
            .wait_timeout_while(guard, WAIT, |l| !l.calls.iter().any(&pred))
            .unwrap();
        let calls = guard.calls.clone();
        drop(guard);
        assert!(!timeout.timed_out(), "expected call never came: {calls:?}");
    }

    fn wait_for_dismissal_of(&self, session: &str) {
        self.wait_for(|c| matches!(c, Call::DismissBefore { session: s, .. } if s == session));
    }
}

struct RecordingPlatform(Recorder);

impl Platform for RecordingPlatform {
    fn check_prerequisites(&self) {}
    fn send_notification(
        &self,
        _title: &str,
        _subtitle: Option<&str>,
        _message: &str,
        session_id: &str,
        _pane_id: Option<&str>,
        _terminal_app: &str,
        _sound: Option<&str>,
        _state: &str,
    ) {
        self.0.push(Call::Send {
            session: session_id.to_string(),
        });
    }
    fn run_poll_loop(&self) {}
    fn navigate_to_pane(&self, _: &str, _: &str) -> Result<(), std::io::Error> {
        Ok(())
    }
    fn should_suppress_notification(&self, _: Option<&str>, _: &str) -> bool {
        self.0.push(Call::Suppress);
        false
    }
    fn dismiss_notification(&self, session_id: &str) {
        self.0.dismissal(Call::Dismiss {
            session: session_id.to_string(),
        });
    }
    fn dismiss_notification_sent_before(&self, session_id: &str, before: Instant) {
        self.0.dismissal(Call::DismissBefore {
            session: session_id.to_string(),
            before,
        });
    }
    fn has_pending_notification(&self, _: &str, _: &str) -> bool {
        self.0.push(Call::HasPending);
        false
    }
}

// ---------------------------------------------------------------------------
// Daemon
// ---------------------------------------------------------------------------

struct Daemon {
    base: String,
    state: AppState,
    recorder: Recorder,
}

impl Daemon {
    /// A daemon on a recording platform that sees exactly `pids` as running.
    async fn with_running(pids: &[u32]) -> Self {
        let recorder = Recorder::default();
        let mut state = State::with_platform(RecordingPlatform(recorder.clone()));
        let pids = pids.to_vec();
        state.process_alive = Arc::new(move |pid| pids.contains(&pid));
        let state: AppState = Arc::new(Mutex::new(state));
        let app = botsignal::build_router(state.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self {
            base,
            state,
            recorder,
        }
    }

    async fn post(&self, path: &str, body: Value) {
        let status = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .post(format!("{}{path}", self.base))
            .json(&body)
            .send()
            .await
            .unwrap()
            .status();
        assert_eq!(status, 200, "{path} {body}");
    }

    async fn add(&self, id: &str, source: &str, pid: u32) {
        let body = json!({"session_id": id, "tmux_pane": PANE, "pid": pid, "source": source});
        self.post("/session-add", body).await;
    }

    async fn remove(&self, id: &str) {
        self.post("/session-remove", json!({"session_id": id}))
            .await;
    }

    fn insert(&self, id: &str, pid: u32) {
        let session = botsignal::models::Session {
            pid: Some(pid),
            ..common::session(id)
        };
        self.state
            .lock()
            .unwrap()
            .sessions
            .insert(id.to_string(), session);
    }
}

// ---------------------------------------------------------------------------
// Each removal path dismisses the removed session's notification
// ---------------------------------------------------------------------------

// Pins the notifications segment's reliance on the registry reporting every
// removal with the time the record was deleted (session-registry § Deregistration).
// @spec REG-049, NOTIF-035
#[tokio::test]
async fn removing_a_session_dismisses_its_notification_with_the_removal_time() {
    let d = Daemon::with_running(&[]).await;
    d.insert("gone", 100);

    let before = Instant::now();
    d.remove("gone").await;
    let after = Instant::now();

    d.recorder.wait_for_dismissal_of("gone");
    let dismissed = d.recorder.dismissed_before();
    assert_eq!(dismissed.len(), 1, "{:?}", d.recorder.calls());
    let (_, at) = dismissed[0];
    assert!(before <= at && at <= after, "removal time out of range");
}

// @spec REG-049, NOTIF-035
#[tokio::test]
async fn reaping_a_session_dismisses_its_notification() {
    let d = Daemon::with_running(&[]).await;
    d.insert("dead", 100);
    let no_cwds = HashMap::new();

    // Two consecutive stale sweeps remove it (REAP-009).
    run_sweep(&mut d.state.lock().unwrap(), &[], &no_cwds);
    run_sweep(&mut d.state.lock().unwrap(), &[], &no_cwds);
    assert!(!d.state.lock().unwrap().sessions.contains_key("dead"));

    d.recorder.wait_for_dismissal_of("dead");
}

// @spec REG-049, NOTIF-035
#[tokio::test]
async fn a_session_replaced_on_its_pane_has_its_notification_dismissed() {
    let d = Daemon::with_running(&[100]).await;
    d.add("old", "startup", 100).await;
    d.add("new", "resume", 100).await;

    d.recorder.wait_for_dismissal_of("old");
    std::thread::sleep(QUIET);
    let dismissed: Vec<String> = d
        .recorder
        .dismissed_before()
        .into_iter()
        .map(|(s, _)| s)
        .collect();
    assert_eq!(dismissed, ["old"]);
}

// @spec REG-014
#[tokio::test]
async fn removing_an_unknown_session_dismisses_nothing() {
    let d = Daemon::with_running(&[]).await;
    d.remove("never-registered").await;

    std::thread::sleep(QUIET);
    assert!(d.recorder.calls().is_empty(), "{:?}", d.recorder.calls());
}

// ---------------------------------------------------------------------------
// What the dismissal does, and that the removal does not wait for it
// ---------------------------------------------------------------------------

// @spec NOTIF-035
#[test]
fn a_removal_only_dismisses_with_the_time_it_is_given() {
    let recorder = Recorder::default();
    let platform: Arc<dyn Platform> = Arc::new(RecordingPlatform(recorder.clone()));
    let removed_at = Instant::now();

    notify::session_removed(&platform, "gone", removed_at);

    recorder.wait_for_dismissal_of("gone");
    std::thread::sleep(QUIET);
    assert_eq!(
        recorder.calls(),
        [Call::DismissBefore {
            session: "gone".into(),
            before: removed_at,
        }],
        "no send, no suppression check, no pending check"
    );
}

// The call runs on a thread of its own, so a removal that waited for its
// dismissal fails here instead of hanging the test.
// @spec NOTIF-036
#[test]
fn a_removal_returns_before_its_dismissal_finishes() {
    let recorder = Recorder::default();
    recorder.hold(true);
    let platform: Arc<dyn Platform> = Arc::new(RecordingPlatform(recorder.clone()));

    let (returned, returns) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        notify::session_removed(&platform, "gone", Instant::now());
        let _ = returned.send(());
    });
    let outcome = returns.recv_timeout(RESPONSE);

    // The dismissal has started and is held open, yet the call has returned.
    let dismissal_started = outcome.is_ok() && {
        recorder.wait_for_dismissal_of("gone");
        true
    };
    recorder.hold(false);
    outcome.expect("session_removed waited for the dismissal");
    assert!(dismissal_started);
}

// Pins the registry's reliance on the report not waiting on the platform
// (notifications § When a session leaves the registry). The daemon and the
// request run on a thread of their own, so a handler that blocked on the
// dismissal fails this test instead of hanging it.
// @spec REG-049, NOTIF-036
#[test]
fn session_remove_responds_while_the_dismissal_is_held() {
    let (ready, daemon) = std::sync::mpsc::channel();
    let (responded, responses) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            let d = Daemon::with_running(&[]).await;
            d.insert("gone", 100);
            d.recorder.hold(true);
            ready.send((d.recorder.clone(), d.state.clone())).unwrap();
            d.remove("gone").await;
            let _ = responded.send(());
        });
    });
    let (recorder, state) = daemon.recv_timeout(RESPONSE).expect("daemon started");

    let outcome = responses.recv_timeout(RESPONSE);
    // The lock is free while the dismissal is still held.
    let lock_was_free = outcome.is_ok() && {
        recorder.wait_for_dismissal_of("gone");
        state.try_lock().is_ok_and(|s| s.sessions.is_empty())
    };
    recorder.hold(false);
    outcome.expect("/session-remove waited for the dismissal");
    assert!(lock_was_free);
}

// ---------------------------------------------------------------------------
// A dismissal thread that cannot be started
// ---------------------------------------------------------------------------

// @spec NOTIF-037
#[test]
fn a_dismissal_thread_that_cannot_start_reports_the_session_and_the_error() {
    let spawned = Err(std::io::Error::other("no threads left"));
    let line =
        notify::dismissal_spawn_report("gone", &spawned).expect("a failed start is reported");
    assert!(line.contains("gone"), "{line}");
    assert!(line.contains("no threads left"), "{line}");
    assert_eq!(line.lines().count(), 1, "{line}");
}

// @spec NOTIF-037
#[test]
fn a_dismissal_thread_that_starts_reports_nothing() {
    let spawned = Ok(std::thread::spawn(|| {}));
    assert_eq!(notify::dismissal_spawn_report("gone", &spawned), None);
}
