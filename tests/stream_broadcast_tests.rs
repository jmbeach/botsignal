//! The in-process event bus.

mod common;

use botsignal::models::{State, StateEvent};
use botsignal::platform::NoopPlatform;

fn removed(id: impl ToString) -> StateEvent {
    StateEvent::SessionRemoved {
        session_id: id.to_string(),
    }
}

/// Fails to compile if a variant is added, removed or changes its fields.
// @spec STREAM-002
#[test]
fn an_event_is_an_added_an_updated_or_a_removed_session() {
    let session = common::session("a");
    for event in [
        StateEvent::SessionAdded {
            session: session.clone(),
        },
        StateEvent::SessionUpdated { session },
        removed("a"),
    ] {
        let id = match event {
            StateEvent::SessionAdded { session } => session.session_id,
            StateEvent::SessionUpdated { session } => session.session_id,
            StateEvent::SessionRemoved { session_id } => session_id,
        };
        assert_eq!(id, "a");
    }
}

// @spec STREAM-001
#[test]
fn announcing_with_no_client_connected_succeeds() {
    State::with_platform(NoopPlatform).broadcast(removed("a"));
}

// @spec STREAM-001
#[tokio::test]
async fn every_subscriber_can_collect_the_last_100_events() {
    let state = State::with_platform(NoopPlatform);
    let mut subscribers = [
        state.broadcast_tx.subscribe(),
        state.broadcast_tx.subscribe(),
    ];

    for n in 0..100 {
        state.broadcast(removed(n));
    }

    for subscriber in &mut subscribers {
        for n in 0..100 {
            match subscriber.recv().await {
                Ok(StateEvent::SessionRemoved { session_id }) => {
                    assert_eq!(session_id, n.to_string());
                }
                other => panic!("expected event {n}, got {other:?}"),
            }
        }
    }
}
