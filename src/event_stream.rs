//! `GET /events`: every change to a session, as Server-Sent Events.

use std::convert::Infallible;
use std::time::Duration;

use axum::extract;
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_util::Stream;
use futures_util::stream;
use tokio::sync::broadcast::{Receiver, error::RecvError};
use tokio::sync::watch;
use tracing::info;

use crate::models::{AppState, Session, StateEvent, StatusResponse};
use crate::routes::{lock_state, populate_last_lines_vec};

/// How long a stream carries nothing before it is sent a comment.
const KEEP_ALIVE: Duration = Duration::from_secs(15);

// @spec STREAM-032, STREAM-036, STREAM-037, STREAM-025
pub async fn events(
    extract::State(state): extract::State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    info!("GET /events");
    let events = stream::unfold(Client::new(state), async |mut client| {
        let event = client.next_event().await?;
        Some((Ok(event), client))
    });
    Sse::new(events).keep_alive(KeepAlive::new().interval(KEEP_ALIVE))
}

/// Wait for `stop`, then tell every event stream to end.
// @spec STREAM-040
pub async fn end_streams_after(state: AppState, stop: impl Future<Output = ()>) {
    stop.await;
    lock_state(&state).streams_ending.send_replace(true);
}

/// One open stream. Dropping it, as axum does when the connection closes, drops
/// its subscription.
struct Client {
    state: AppState,
    ending: watch::Receiver<bool>,
    /// `None` until the first snapshot is taken.
    changes: Option<Receiver<StateEvent>>,
}

impl Client {
    fn new(state: AppState) -> Self {
        let ending = lock_state(&state).streams_ending.subscribe();
        Self {
            state,
            ending,
            changes: None,
        }
    }

    /// The next event to send, or `None` when the stream is to end. The first
    /// is a snapshot, which is sent even if the stream is to end after it.
    // @spec STREAM-015, STREAM-038, STREAM-039
    async fn next_event(&mut self) -> Option<Event> {
        let Some(changes) = &mut self.changes else {
            let (event, changes) = snapshot(&self.state).await;
            self.changes = Some(changes);
            return Some(event);
        };
        let ending = async {
            // An error means the sender is gone, and the daemon with it.
            let _ = self.ending.wait_for(|ending| *ending).await;
        };
        tokio::select! {
            biased;
            () = ending => None,
            event = next_change(&self.state, changes) => Some(event),
        }
    }
}

/// Wait for the next change and turn it into its event. A client that missed
/// one is sent a snapshot in place of everything still waiting for it.
// @spec STREAM-018, STREAM-019, STREAM-021, STREAM-023, STREAM-043, STREAM-045
async fn next_change(state: &AppState, changes: &mut Receiver<StateEvent>) -> Event {
    match changes.recv().await {
        Ok(StateEvent::SessionAdded { session }) => session_event("session_added", session).await,
        Ok(StateEvent::SessionUpdated { session }) => {
            session_event("session_updated", session).await
        }
        Ok(StateEvent::SessionRemoved { session_id }) => event(
            "session_removed",
            &serde_json::json!({ "session_id": session_id }),
        ),
        Err(error) => {
            // `Closed` cannot happen while `state` holds the sender.
            if let RecvError::Lagged(missed) = error {
                info!(missed, "event stream fell behind; sending a new snapshot");
            }
            let (event, afresh) = snapshot(state).await;
            *changes = afresh;
            event
        }
    }
}

/// Every session, and a subscription to every change made after they were
/// copied.
// @spec STREAM-017
async fn snapshot(state: &AppState) -> (Event, Receiver<StateEvent>) {
    let (sessions, changes) = {
        let s = lock_state(state);
        let sessions = s.sessions.values().cloned().collect();
        (sessions, s.broadcast_tx.subscribe())
    };
    let claudes = with_last_lines(sessions).await;
    (event("snapshot", &StatusResponse { claudes }), changes)
}

async fn session_event(name: &str, session: Session) -> Event {
    let sessions = with_last_lines(vec![session]).await;
    event(name, &serde_json::json!({ "session": sessions[0] }))
}

/// Fill in each session's transcript preview. The reads can be slow, so they
/// run off the async workers.
// @spec STREAM-016, STREAM-022
async fn with_last_lines(mut sessions: Vec<Session>) -> Vec<Session> {
    tokio::task::spawn_blocking(move || {
        populate_last_lines_vec(&mut sessions);
        sessions
    })
    .await
    .expect("reading transcript previews should not panic")
}

// @spec STREAM-035
fn event(name: &str, payload: &impl serde::Serialize) -> Event {
    Event::default()
        .event(name)
        .json_data(payload)
        .expect("session records should serialize")
}
