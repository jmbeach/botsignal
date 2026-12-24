//! The session record's `pid`: wire form, registration, and the strike clearing
//! that registration and removal perform.

mod common;

use botsignal::models::{AppState, State};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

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

async fn post(base: &str, path: &str, body: Value) -> u16 {
    reqwest::Client::new()
        .post(format!("{base}{path}"))
        .json(&body)
        .send()
        .await
        .unwrap()
        .status()
        .as_u16()
}

/// The sessions `/status` reports, as raw JSON.
async fn status(base: &str) -> Vec<Value> {
    let body: Value = reqwest::get(format!("{base}/status"))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    body["claudes"].as_array().unwrap().clone()
}

// @spec REG-002
#[test]
fn unknown_pid_is_emitted_as_null() {
    let record = serde_json::to_value(common::session("sess-1")).unwrap();
    assert_eq!(record.as_object().unwrap().get("pid"), Some(&Value::Null));
}

// @spec REG-001, REG-032
#[tokio::test]
async fn registered_pid_is_reported_without_checking_the_process_exists() {
    let (base, _state) = start_server().await;
    // Beyond any pid macOS assigns, so no such process exists.
    let body = json!({"session_id": "sess-1", "pid": 4_000_000_000u32});
    assert_eq!(post(&base, "/session-add", body).await, 200);
    assert_eq!(status(&base).await[0]["pid"], json!(4_000_000_000u32));
}

// @spec REG-032
#[tokio::test]
async fn registering_again_without_a_pid_clears_the_old_one() {
    let (base, _state) = start_server().await;
    post(
        &base,
        "/session-add",
        json!({"session_id": "sess-1", "pid": 100}),
    )
    .await;
    assert_eq!(status(&base).await[0]["pid"], json!(100));

    post(&base, "/session-add", json!({"session_id": "sess-1"})).await;
    assert_eq!(status(&base).await[0].get("pid"), Some(&Value::Null));
}

// @spec REG-035
#[tokio::test]
async fn malformed_pid_is_rejected_and_changes_nothing() {
    let (base, _state) = start_server().await;
    post(
        &base,
        "/session-add",
        json!({"session_id": "known", "cwd": "/before"}),
    )
    .await;
    let before = status(&base).await;

    for pid in [
        json!(-1),
        json!(1.5),
        json!(4_294_967_296u64),
        json!("100"),
        json!(true),
    ] {
        for id in ["known", "new"] {
            let body = json!({"session_id": id, "cwd": "/after", "pid": pid});
            assert_eq!(
                post(&base, "/session-add", body).await,
                422,
                "pid {pid}, session {id}"
            );
        }
    }
    assert_eq!(status(&base).await, before);
}

// @spec REG-035
#[tokio::test]
async fn smallest_largest_and_null_pids_are_accepted() {
    let (base, _state) = start_server().await;
    for pid in [json!(0), json!(u32::MAX), Value::Null] {
        let body = json!({"session_id": "sess-1", "pid": pid});
        assert_eq!(post(&base, "/session-add", body).await, 200, "pid {pid}");
        assert_eq!(status(&base).await[0].get("pid"), Some(&pid));
    }
}

/// Each request clears the named session's strike and leaves other strikes alone.
async fn assert_clears_only_its_own_strike(path: &str) {
    let (base, state) = start_server().await;
    for id in ["mine", "other"] {
        post(&base, "/session-add", json!({"session_id": id})).await;
        state.lock().unwrap().stale_candidates.insert(id.into());
    }
    assert_eq!(post(&base, path, json!({"session_id": "mine"})).await, 200);

    let left: Vec<String> = state
        .lock()
        .unwrap()
        .stale_candidates
        .iter()
        .cloned()
        .collect();
    assert_eq!(left, ["other"]);
}

// @spec REG-033
#[tokio::test]
async fn registering_a_session_clears_its_strike() {
    assert_clears_only_its_own_strike("/session-add").await;
}

// @spec REG-034
#[tokio::test]
async fn removing_a_session_clears_its_strike() {
    assert_clears_only_its_own_strike("/session-remove").await;
}

// @spec REG-034
#[tokio::test]
async fn removing_an_unregistered_session_clears_its_strike() {
    let (base, state) = start_server().await;
    state.lock().unwrap().stale_candidates.insert("gone".into());
    assert_eq!(
        post(&base, "/session-remove", json!({"session_id": "gone"})).await,
        200
    );
    assert!(state.lock().unwrap().stale_candidates.is_empty());
}
