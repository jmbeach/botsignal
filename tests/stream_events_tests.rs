//! What a client of `GET /events` is sent, over real connections.

mod common;
mod event_stream_support;

use botsignal::models::{
    AppState, NotifyRequest, PinRequest, Session, SessionRemoveRequest, StateEvent,
    StateUpdateRequest,
};
use event_stream_support::{API_KEY, EventStream, post, serve, state_with};
use tokio::sync::broadcast::{Receiver, error::TryRecvError};

fn idle(id: &str) -> Session {
    Session {
        current_state: Some("idle".into()),
        last_updated: Some("2000-01-01T00:00:00+00:00".into()),
        ..common::session(id)
    }
}

fn state_update(id: &str, state: &str) -> StateUpdateRequest {
    StateUpdateRequest {
        session_id: id.into(),
        state: state.into(),
    }
}

fn stop_notification(id: &str) -> NotifyRequest {
    NotifyRequest {
        session_id: id.into(),
        message: "done".into(),
        title: "Claude finished".into(),
        notification_type: Some("stop".into()),
        tmux_pane: None,
    }
}

fn pin(id: &str, pinned: bool) -> PinRequest {
    PinRequest {
        session_id: id.into(),
        pinned,
    }
}

// ---------------------------------------------------------------------------
// The snapshot
// ---------------------------------------------------------------------------

// @spec STREAM-015
#[tokio::test]
async fn the_first_event_is_a_snapshot_of_every_session() {
    let base = serve(state_with([idle("a"), idle("b")])).await;

    let snapshot = EventStream::open(&base).await.snapshot().await;

    let mut ids: Vec<&str> = snapshot["claudes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["session_id"].as_str().unwrap())
        .collect();
    ids.sort();
    assert_eq!(ids, ["a", "b"]);
}

// @spec STREAM-015
#[tokio::test]
async fn the_snapshot_of_no_sessions_is_an_empty_list() {
    let base = serve(state_with([])).await;

    let snapshot = EventStream::open(&base).await.snapshot().await;

    assert_eq!(snapshot, serde_json::json!({"claudes": []}));
}

// @spec STREAM-036
#[tokio::test]
async fn a_reconnecting_client_is_sent_a_snapshot_whatever_event_it_saw_last() {
    let base = serve(state_with([idle("a")])).await;
    let response = reqwest::Client::new()
        .get(format!("{base}/events"))
        .bearer_auth(API_KEY)
        .header("Last-Event-ID", "7")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200);

    let snapshot = EventStream::new(response).snapshot().await;

    assert_eq!(snapshot["claudes"][0]["session_id"], "a");
}

// ---------------------------------------------------------------------------
// Events after the snapshot
// ---------------------------------------------------------------------------

// @spec STREAM-035, STREAM-019
#[tokio::test]
async fn an_event_is_its_name_and_its_payload_on_a_line_each() {
    let base = serve(state_with([idle("a")])).await;
    let mut stream = EventStream::open(&base).await;
    stream.snapshot().await;

    let remove = SessionRemoveRequest {
        session_id: "a".into(),
    };
    post(&base, "/session-remove", &remove).await;

    assert_eq!(
        stream.next_text().await.unwrap(),
        "event: session_removed\ndata: {\"session_id\":\"a\"}\n\n"
    );
}

// @spec STREAM-003, STREAM-018, REG-012
#[tokio::test]
async fn a_registration_is_sent_as_session_added_even_for_a_known_session() {
    let base = serve(state_with([])).await;
    let mut stream = EventStream::open(&base).await;
    stream.snapshot().await;

    for _ in 0..2 {
        post(&base, "/session-add", &common::session_add_request("a")).await;

        let (name, data) = stream.next().await;
        assert_eq!(name, "session_added");
        assert_eq!(data["session"]["session_id"], "a");
    }
}

// @spec STREAM-004, STREAM-019
#[tokio::test]
async fn a_removal_is_sent_only_for_a_session_that_was_registered() {
    let base = serve(state_with([idle("a")])).await;
    let mut stream = EventStream::open(&base).await;
    stream.snapshot().await;

    for id in ["unknown", "a"] {
        let remove = SessionRemoveRequest {
            session_id: id.into(),
        };
        post(&base, "/session-remove", &remove).await;
    }

    let (name, data) = stream.next().await;
    assert_eq!(name, "session_removed");
    assert_eq!(data, serde_json::json!({"session_id": "a"}));
}

// A state change by either hook endpoint and a pin toggle all arrive in the
// same shape, holding the whole session as `GET /status` returns it.
// @spec STREAM-006, STREAM-007, STREAM-008, STREAM-021, STREAM-016
#[tokio::test]
async fn every_change_is_sent_as_session_updated_with_the_whole_session() {
    let base = serve(state_with([idle("a")])).await;
    let mut stream = EventStream::open(&base).await;
    stream.snapshot().await;

    post(&base, "/state-update", &state_update("a", "active")).await;
    let by_state_update = assert_update_matches_status(&base, &mut stream).await;
    assert_eq!(by_state_update["current_state"], "active");

    post(&base, "/notify", &stop_notification("a")).await;
    let by_notify = assert_update_matches_status(&base, &mut stream).await;
    assert_eq!(by_notify["current_state"], "idle");

    post(&base, "/pin", &pin("a", true)).await;
    let by_pin = assert_update_matches_status(&base, &mut stream).await;
    assert_eq!(by_pin["pinned"], true);
}

/// The session in the next event, required to be a `session_updated` holding
/// exactly what `GET /status` lists.
async fn assert_update_matches_status(base: &str, stream: &mut EventStream) -> serde_json::Value {
    let (name, data) = stream.next().await;
    assert_eq!(name, "session_updated");
    let status: serde_json::Value = reqwest::Client::new()
        .get(format!("{base}/status"))
        .bearer_auth(API_KEY)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        data,
        serde_json::json!({"session": status["claudes"][0]}),
        "the event should hold the session as /status returns it"
    );
    data["session"].clone()
}

// ---------------------------------------------------------------------------
// What is announced on the bus
// ---------------------------------------------------------------------------

fn subscribe(state: &AppState) -> Receiver<StateEvent> {
    state.lock().unwrap().broadcast_tx.subscribe()
}

fn assert_one_update(events: &mut Receiver<StateEvent>, case: &str) {
    match events.try_recv() {
        Ok(StateEvent::SessionUpdated { session }) => assert_eq!(session.session_id, "a", "{case}"),
        other => panic!("{case}: expected SessionUpdated, got {other:?}"),
    }
    assert_silent(events, case);
}

fn assert_silent(events: &mut Receiver<StateEvent>, case: &str) {
    match events.try_recv() {
        Err(TryRecvError::Empty) => {}
        other => panic!("{case}: expected nothing, got {other:?}"),
    }
}

// @spec STREAM-006, STREAM-007, STREAM-008
#[tokio::test]
async fn a_request_that_changes_the_session_is_announced_once() {
    let state = state_with([idle("a")]);
    let mut events = subscribe(&state);
    let base = serve(state).await;

    post(&base, "/state-update", &state_update("a", "active")).await;
    assert_one_update(&mut events, "/state-update");
    post(&base, "/notify", &stop_notification("a")).await;
    assert_one_update(&mut events, "/notify");
    post(&base, "/pin", &pin("a", true)).await;
    assert_one_update(&mut events, "/pin");
    post(&base, "/pin", &pin("a", false)).await;
    assert_one_update(&mut events, "/pin off");
}

// @spec STREAM-030, REG-024
#[tokio::test]
async fn a_repeated_state_is_not_announced_but_still_refreshes_last_updated() {
    for path in ["/state-update", "/notify"] {
        let state = state_with([idle("a")]);
        let mut events = subscribe(&state);
        let base = serve(state.clone()).await;

        if path == "/notify" {
            post(&base, path, &stop_notification("a")).await;
        } else {
            post(&base, path, &state_update("a", "idle")).await;
        }

        assert_silent(&mut events, path);
        assert_ne!(
            state.lock().unwrap().sessions["a"].last_updated,
            idle("a").last_updated,
            "{path}"
        );
    }
}

// @spec STREAM-030
#[tokio::test]
async fn a_pin_already_set_is_not_announced() {
    let state = state_with([Session {
        pinned: true,
        ..idle("a")
    }]);
    let mut events = subscribe(&state);
    let base = serve(state).await;

    post(&base, "/pin", &pin("a", true)).await;

    assert_silent(&mut events, "/pin");
}

// ---------------------------------------------------------------------------
// Connections
// ---------------------------------------------------------------------------

// @spec STREAM-021
#[tokio::test]
async fn every_connected_client_is_sent_each_change_once() {
    let base = serve(state_with([idle("a")])).await;
    let mut streams = [
        EventStream::open(&base).await,
        EventStream::open(&base).await,
    ];
    for stream in &mut streams {
        stream.snapshot().await;
    }

    post(&base, "/state-update", &state_update("a", "active")).await;
    post(&base, "/pin", &pin("a", true)).await;

    for stream in &mut streams {
        let (_, first) = stream.next().await;
        assert_eq!(first["session"]["current_state"], "active");
        assert_eq!(first["session"]["pinned"], false);
        let (_, second) = stream.next().await;
        assert_eq!(second["session"]["pinned"], true);
    }
}

// Nothing is announced after the client leaves, so only its leaving can have
// ended the subscription.
// @spec STREAM-025
#[tokio::test]
async fn a_client_that_disconnects_is_unsubscribed_without_another_event() {
    let state = state_with([]);
    let base = serve(state.clone()).await;
    let mut stream = EventStream::open(&base).await;
    stream.snapshot().await;
    let subscribers = || state.lock().unwrap().broadcast_tx.receiver_count();
    assert_eq!(subscribers(), 1);

    drop(stream);

    while subscribers() > 0 {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
}
