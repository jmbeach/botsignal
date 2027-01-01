//! A client for `GET /events`, and a daemon to point it at.

// Each test file compiles this module separately and rarely uses all of it.
#![allow(dead_code)]

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use botsignal::build_authenticated_router;
use botsignal::models::{AppState, Session, State};
use botsignal::platform::NoopPlatform;

pub const API_KEY: &str = "event-stream-test-key";

pub fn state_with(sessions: impl IntoIterator<Item = Session>) -> AppState {
    let mut state = State::with_platform(NoopPlatform);
    for session in sessions {
        state.sessions.insert(session.session_id.clone(), session);
    }
    Arc::new(Mutex::new(state))
}

/// Serve the authenticated router on `addr` and return the address it got.
pub async fn serve_on(state: AppState, addr: &str) -> SocketAddr {
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let router = build_authenticated_router(state, API_KEY);
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    addr
}

/// Serve the authenticated router on loopback and return its base URL.
pub async fn serve(state: AppState) -> String {
    format!("http://{}", serve_on(state, "127.0.0.1:0").await)
}

/// POST `body` with the API key and require a `200`.
pub async fn post(base: &str, path: &str, body: &impl serde::Serialize) {
    let response = reqwest::Client::new()
        .post(format!("{base}{path}"))
        .bearer_auth(API_KEY)
        .json(body)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 200, "POST {path}");
}

/// The name and payload of a Server-Sent Event, required to be exactly one
/// `event:` line and one `data:` line.
pub fn parse_event(text: &str) -> (String, serde_json::Value) {
    let event = text.strip_suffix("\n\n").expect("a blank line at the end");
    let lines: Vec<&str> = event.lines().collect();
    let [event, data] = lines[..] else {
        panic!("an event should be two lines, got: {text:?}");
    };
    let name = event.strip_prefix("event: ").expect("an event: line");
    let data = data.strip_prefix("data: ").expect("a data: line");
    (name.to_string(), serde_json::from_str(data).unwrap())
}

/// An open `GET /events` response.
pub struct EventStream {
    response: reqwest::Response,
    received: String,
}

impl EventStream {
    pub fn new(response: reqwest::Response) -> Self {
        Self {
            response,
            received: String::new(),
        }
    }

    pub async fn open(base: &str) -> Self {
        let response = reqwest::Client::new()
            .get(format!("{base}/events"))
            .bearer_auth(API_KEY)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        Self::new(response)
    }

    /// The text of the next event or comment, or `None` once the response ends.
    pub async fn next_text(&mut self) -> Option<String> {
        loop {
            if let Some(end) = self.received.find("\n\n") {
                let rest = self.received.split_off(end + 2);
                return Some(std::mem::replace(&mut self.received, rest));
            }
            let chunk = self.response.chunk().await.unwrap()?;
            self.received.push_str(std::str::from_utf8(&chunk).unwrap());
        }
    }

    /// The next event, which must exist.
    pub async fn next(&mut self) -> (String, serde_json::Value) {
        parse_event(&self.next_text().await.expect("the stream should be open"))
    }

    /// The first event's payload, which must be a snapshot's.
    pub async fn snapshot(&mut self) -> serde_json::Value {
        let (name, data) = self.next().await;
        assert_eq!(name, "snapshot");
        data
    }
}
