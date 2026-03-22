// Integration tests for focused-pane notification suppression.
//
// These tests are in the RED (failing) phase of TDD.
//
// They reference:
//   - `claudewatch::tmux::should_suppress_notification` — not yet implemented → compile error
//   - `State::with_notifier_and_pending_and_runner_and_activator` (or direct field set) — may need adjusting
//   - Suppression in the POST /notify handler — not yet implemented → runtime failure
//
// The tests MUST fail. Do NOT add implementation code here.

use claudewatch::models::{AppState, NotifyRequest, PendingNotification, Session, State};
use claudewatch::tmux::{CommandRunner, NativeAppActivator, NoopCommandRunner, NoopNativeAppActivator};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

// ---------------------------------------------------------------------------
// TrackingNotifier — records every call to send() in a shared PendingList
// ---------------------------------------------------------------------------

struct TrackingNotifier {
    pending: claudewatch::models::PendingList,
}

impl TrackingNotifier {
    fn new(pending: claudewatch::models::PendingList) -> Self {
        Self { pending }
    }
}

impl claudewatch::models::Notifier for TrackingNotifier {
    fn send(
        &self,
        _title: &str,
        _subtitle: Option<&str>,
        _message: &str,
        session_id: &str,
        pane_id: Option<&str>,
        terminal_app: &str,
    ) {
        let mut list = self.pending.lock().unwrap();
        list.push_back(PendingNotification {
            session_id: session_id.to_string(),
            pane_id: pane_id.map(|s| s.to_string()),
            terminal_app: terminal_app.to_string(),
            handle: None,
        });
    }
}

fn count_pending_for_session(
    pending: &claudewatch::models::PendingList,
    session_id: &str,
) -> usize {
    let list = pending.lock().unwrap();
    list.iter().filter(|n| n.session_id == session_id).count()
}

// ---------------------------------------------------------------------------
// FocusedPaneCommandRunner — a CommandRunner whose run_with_output always
// returns "1 1 1\n", making is_pane_focused() report the pane as focused.
// ---------------------------------------------------------------------------

struct FocusedPaneCommandRunner;

impl CommandRunner for FocusedPaneCommandRunner {
    fn run(&self, _program: &str, _args: &[&str]) -> Result<(), std::io::Error> {
        Ok(())
    }

    // run_with_output doesn't exist on the trait yet — this will fail to
    // compile until the implementation is added (desired RED state).
    fn run_with_output(
        &self,
        _program: &str,
        _args: &[&str],
    ) -> Result<std::process::Output, std::io::Error> {
        Ok(std::process::Output {
            status: std::process::ExitStatus::default(),
            stdout: b"1 1 1\n".to_vec(),
            stderr: Vec::new(),
        })
    }
}

// ---------------------------------------------------------------------------
// FrontmostMockActivator — NativeAppActivator that always reports the terminal
// app as found (i.e., frontmost PID matches its pid), with window_count = 1.
// ---------------------------------------------------------------------------

struct FrontmostMockActivator {
    pid: i32,
}

impl NativeAppActivator for FrontmostMockActivator {
    fn find_app(&self, _app_name: &str) -> Option<i32> {
        Some(self.pid)
    }
    fn raise_window(&self, _pid: i32) {}
    fn click_titlebar(&self, _pid: i32) {}

    fn window_count(&self, _pid: i32) -> usize {
        1
    }

    fn frontmost_pid(&self) -> Option<i32> {
        Some(self.pid)
    }
}

// ---------------------------------------------------------------------------
// Server helpers
// ---------------------------------------------------------------------------

/// Spin up a server whose state uses a FocusedPaneCommandRunner and a
/// FrontmostMockActivator, so that should_suppress_notification() returns true.
/// The TrackingNotifier records calls to send() in the supplied pending list.
async fn start_server_with_focused_pane(
    tracking_pending: claudewatch::models::PendingList,
    state_pending: claudewatch::models::PendingList,
) -> String {
    let notifier = TrackingNotifier::new(tracking_pending.clone());
    let (broadcast_tx, _) = tokio::sync::broadcast::channel(100);

    let mut state_inner = State {
        sessions: std::collections::HashMap::new(),
        stale_candidates: std::collections::HashSet::new(),
        notifier: Arc::new(notifier),
        terminal_app: "Terminal".to_string(),
        pending_list: state_pending,
        tmux_resolver: Arc::new(|_| None),
        broadcast_tx,
        command_runner: Arc::new(FocusedPaneCommandRunner),
        app_activator: Arc::new(FrontmostMockActivator { pid: 9999 }),
    };

    state_inner.sessions.insert(
        "sess-focus".into(),
        Session {
            session_id: "sess-focus".into(),
            transcript_path: None,
            cwd: None,
            permission_mode: None,
            tmux_pane: Some("%42".into()),
            terminal_app: Some("Terminal".into()),
            current_state: Some("active".into()),
            last_lines: None,
            last_updated: None,
            branch: None,
            tmux_session_name: None,
            tmux_window_name: None,
            pinned: false,
        },
    );

    let state: AppState = Arc::new(Mutex::new(state_inner));
    let app = claudewatch::build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

// ---------------------------------------------------------------------------
// cla-42s8: should_suppress — no tmux_pane + NOT frontmost → return false
//
// When there is no tmux_pane AND the terminal is not found (NoopNativeAppActivator
// returns None from find_app), should_suppress_notification must return false
// (do not suppress — proceed to send the notification).
// ---------------------------------------------------------------------------

#[test]
fn should_suppress_returns_false_when_no_tmux_pane_and_terminal_not_frontmost() {
    // `should_suppress_notification` does not exist yet → compile error = RED phase
    let runner = NoopCommandRunner;
    let activator = NoopNativeAppActivator; // find_app returns None → not frontmost

    let suppress = claudewatch::tmux::should_suppress_notification(
        None,           // tmux_pane: no pane
        "Terminal",     // terminal_app
        &runner,
        &activator,
        None,           // frontmost_pid: unknown / not frontmost
    );

    assert!(
        !suppress,
        "should_suppress_notification should return false when there is no tmux_pane \
         and the terminal is not frontmost (find_app returned None)"
    );
}

// ---------------------------------------------------------------------------
// cla-ibhm: POST /notify suppresses notification but updates session state
//
// When the source pane is fully focused (FocusedPaneCommandRunner returns "1 1 1")
// AND the terminal is frontmost (FrontmostMockActivator returns Some(pid)):
//   - notifier.send() should NOT be called (tracking_pending stays empty)
//   - session state should still transition to "idle" for notification_type "stop"
// ---------------------------------------------------------------------------

#[tokio::test]
async fn notify_suppresses_send_but_still_updates_state_when_pane_is_focused() {
    let tracking_pending: claudewatch::models::PendingList =
        Arc::new(Mutex::new(VecDeque::new()));
    let state_pending: claudewatch::models::PendingList =
        Arc::new(Mutex::new(VecDeque::new()));

    let base =
        start_server_with_focused_pane(tracking_pending.clone(), state_pending.clone()).await;
    let client = reqwest::Client::new();

    let resp = client
        .post(format!("{base}/notify"))
        .json(&NotifyRequest {
            session_id: "sess-focus".into(),
            message: "Claude has stopped".into(),
            title: "Idle".into(),
            notification_type: Some("stop".into()),
            tmux_pane: Some("%42".into()),
        })
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200, "POST /notify should return 200 even when suppressed");

    // The tracking notifier should NOT have been called — send() was suppressed.
    // This assertion FAILS until suppression is implemented in the notify handler.
    let send_count = count_pending_for_session(&tracking_pending, "sess-focus");
    assert_eq!(
        send_count, 0,
        "notifier.send() should NOT be called when the pane is focused (got {send_count} calls)"
    );

    // Verify state was still updated to "idle" for notification_type "stop".
    let status_resp = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap();
    assert_eq!(status_resp.status(), 200);

    let body: serde_json::Value = status_resp.json().await.unwrap();
    let sessions = body["claudes"].as_array().unwrap();
    let session = sessions
        .iter()
        .find(|s| s["session_id"] == "sess-focus")
        .expect("sess-focus should still be in sessions list");

    assert_eq!(
        session["current_state"], "idle",
        "session state should have transitioned to 'idle' for notification_type 'stop', \
         even though the desktop notification was suppressed"
    );
}

// ---------------------------------------------------------------------------
// cla-rdvd: POST /notify suppresses notification but still dedupes pending list
//
// Pre-populate the state pending list with a stale entry for "sess-focus",
// then POST /notify with a focused pane.
//   - The stale pending entry should be removed (dedup still runs)
//   - notifier.send() should NOT be called (no new entry added)
//   - Session state should update
// ---------------------------------------------------------------------------

#[tokio::test]
async fn notify_dedupes_existing_pending_but_does_not_add_new_entry_when_suppressed() {
    let tracking_pending: claudewatch::models::PendingList =
        Arc::new(Mutex::new(VecDeque::new()));

    // Pre-populate state_pending with a stale entry for "sess-focus"
    let state_pending: claudewatch::models::PendingList =
        Arc::new(Mutex::new(VecDeque::from([PendingNotification {
            session_id: "sess-focus".to_string(),
            pane_id: Some("%42".to_string()),
            terminal_app: "Terminal".to_string(),
            handle: None,
        }])));

    let base =
        start_server_with_focused_pane(tracking_pending.clone(), state_pending.clone()).await;
    let client = reqwest::Client::new();

    // Confirm the stale entry is there before the request
    {
        let list = state_pending.lock().unwrap();
        assert_eq!(
            list.len(),
            1,
            "precondition: state_pending should have 1 stale entry before POST /notify"
        );
    }

    let resp = client
        .post(format!("{base}/notify"))
        .json(&NotifyRequest {
            session_id: "sess-focus".into(),
            message: "Claude needs permission".into(),
            title: "Permission needed".into(),
            notification_type: Some("permission_prompt".into()),
            tmux_pane: Some("%42".into()),
        })
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200, "POST /notify should return 200");

    // The stale pending entry for "sess-focus" should have been removed (dedup ran).
    // This assertion FAILS until suppression (which preserves dedup) is implemented.
    {
        let list = state_pending.lock().unwrap();
        let remaining_for_session = list
            .iter()
            .filter(|n| n.session_id == "sess-focus")
            .count();
        assert_eq!(
            remaining_for_session, 0,
            "dedup should have removed the stale pending entry for sess-focus, \
             but {remaining_for_session} entr(ies) remain"
        );
    }

    // notifier.send() was NOT called — no new entry added to the tracking list.
    // This assertion FAILS until suppression is implemented.
    let send_count = count_pending_for_session(&tracking_pending, "sess-focus");
    assert_eq!(
        send_count, 0,
        "notifier.send() should NOT be called when pane is focused; \
         got {send_count} send call(s)"
    );

    // State should still have updated to "waiting_for_permission"
    let status_resp = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap();
    let body: serde_json::Value = status_resp.json().await.unwrap();
    let sessions = body["claudes"].as_array().unwrap();
    let session = sessions
        .iter()
        .find(|s| s["session_id"] == "sess-focus")
        .expect("sess-focus should still exist");

    assert_eq!(
        session["current_state"], "waiting_for_permission",
        "session state should still update to 'waiting_for_permission' even when suppressed"
    );
}
