mod common;

use botsignal::models::{AppState, SessionAddRequest, State, StateEvent, StatusResponse};
use botsignal::process_discovery::ProcessInfo;
use botsignal::reaper::{run_sweep_shared, sweep_listing};
use std::sync::{Arc, Mutex};

/// Spin up the daemon on a random port and return (base_url, shared_state).
async fn start_server() -> (String, AppState) {
    let state: AppState = Arc::new(Mutex::new(State::with_platform(
        botsignal::platform::NoopPlatform,
    )));
    let app = botsignal::build_router(state.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{addr}"), state)
}

// @spec REAP-004, REAP-008, REAP-009, REG-015, STREAM-005
#[tokio::test]
async fn stale_session_reaped_after_grace_period() {
    let (base, state) = start_server().await;
    let client = reqwest::Client::new();

    // Add a session via HTTP
    let resp = client
        .post(format!("{base}/session-add"))
        .json(&SessionAddRequest {
            cwd: Some("/tmp/fake-project".into()),
            ..common::session_add_request("sess-stale")
        })
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);

    // Verify session exists
    let status: StatusResponse = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(status.claudes.len(), 1);

    // First sweep with no matching processes — should mark as stale candidate but NOT remove
    let no_processes = vec![];
    run_sweep_shared(&state, &no_processes);

    let status: StatusResponse = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        status.claudes.len(),
        1,
        "session should survive first sweep (grace period)"
    );

    // Second sweep with no matching processes — session was stale candidate, now should be removed
    let mut events = state.lock().unwrap().broadcast_tx.subscribe();
    run_sweep_shared(&state, &no_processes);

    let status: StatusResponse = client
        .get(format!("{base}/status"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(
        status.claudes.is_empty(),
        "session should be removed after two consecutive stale sweeps"
    );
    match events.try_recv() {
        Ok(StateEvent::SessionRemoved { session_id }) => assert_eq!(session_id, "sess-stale"),
        other => panic!("the removal should be announced, got {other:?}"),
    }
    assert!(events.try_recv().is_err(), "it should be announced once");
}

/// Pins the registry's decision that `/session-add` clears a session's strike
/// (REG-033), which lets the reaper count strikes per registration.
///
/// A sweep lists processes, then the session resumes in a new process before the
/// sweep evaluates it. The list predates the new pid, so it earns a first strike,
/// not a second.
// @spec REAP-008
#[tokio::test]
async fn session_resumed_during_a_sweep_is_not_reaped_on_its_old_strike() {
    let (base, state) = start_server().await;
    let client = reqwest::Client::new();
    let register = |pid: u32| {
        client
            .post(format!("{base}/session-add"))
            .json(&serde_json::json!({"session_id": "resumed", "pid": pid}))
            .send()
    };
    let sweep = |pid: u32| {
        let process = ProcessInfo {
            pid,
            parent_pid: None,
            cwd: "/home/user/project".into(),
            start_time: std::time::SystemTime::now(),
        };
        run_sweep_shared(&state, &[process]);
    };

    assert_eq!(register(100).await.unwrap().status(), 200);
    sweep(999);
    assert!(state.lock().unwrap().stale_candidates.contains("resumed"));

    assert_eq!(register(200).await.unwrap().status(), 200);
    sweep(999);
    assert!(
        state.lock().unwrap().sessions.contains_key("resumed"),
        "a live session was deleted on a strike earned by its previous process"
    );

    sweep(200);
    assert!(state.lock().unwrap().stale_candidates.is_empty());
}

/// Pins the registry's decision that `/session-add` clears a session's strike
/// (REG-033): a strike from before a skipped sweep is gone once the session
/// registers again.
// @spec REAP-024
#[tokio::test]
async fn registering_during_a_skipped_sweep_starts_the_strikes_over() {
    let (base, state) = start_server().await;
    let client = reqwest::Client::new();
    let register = || {
        client
            .post(format!("{base}/session-add"))
            .json(&common::session_add_request("again"))
            .send()
    };

    assert_eq!(register().await.unwrap().status(), 200);
    sweep_listing(&state, Some(&[]));
    assert!(state.lock().unwrap().stale_candidates.contains("again"));

    sweep_listing(&state, None);
    assert_eq!(register().await.unwrap().status(), 200);
    sweep_listing(&state, None);
    assert!(state.lock().unwrap().stale_candidates.is_empty());

    sweep_listing(&state, Some(&[]));
    assert!(state.lock().unwrap().sessions.contains_key("again"));
}
