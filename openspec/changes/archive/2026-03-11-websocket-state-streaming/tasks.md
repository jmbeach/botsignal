## 1. State Event Model & Broadcast Channel

- [x] 1.1 Define `StateEvent` enum in `models.rs` with variants: `SessionAdded { session: Session }`, `SessionRemoved { session_id: String }`, `StateChanged { session_id: String, state: String }`
- [x] 1.2 Add `tokio::sync::broadcast::Sender<StateEvent>` field to the `State` struct and initialize it in `Default` and `with_notifier` / `with_notifier_and_pending` constructors
- [x] 1.3 Add a helper method on `State` (or a free function) to send events on the broadcast channel, logging but ignoring send errors (no receivers)

## 2. Emit Broadcast Events from Mutation Points

- [x] 2.1 Emit `SessionAdded` event in `routes::session_add` after inserting the session
- [x] 2.2 Emit `SessionRemoved` event in `routes::session_remove` after removing the session
- [x] 2.3 Emit `StateChanged` event in `routes::state_update` after updating session state
- [x] 2.4 Emit `StateChanged` event in `routes::notify` after updating session state as a side effect
- [x] 2.5 Emit `SessionRemoved` events in the stale session reaper (`reaper.rs`) when sessions are reaped

## 3. WebSocket Endpoint & Auth

- [x] 3.1 Add the `ws` feature flag for axum in `Cargo.toml` (e.g., `axum = { version = "0.8", features = ["ws"] }`)
- [x] 3.2 Create a `ws_handler` function in `routes.rs` that first checks if the bind address is loopback (127.0.0.1 or ::1) and returns 403 Forbidden if not
- [x] 3.3 Extract the `token` query parameter, validate it against the API key, and reject with 401 if invalid
- [x] 3.4 On successful auth, accept the WebSocket upgrade and spawn a task to handle the connection
- [x] 3.5 Register the `/ws` route in `lib.rs` — add it outside the auth middleware layer (it handles its own auth)
- [x] 3.6 Pass the bind address into the `/ws` handler (via Extension or router state) so it can enforce the loopback check

## 4. WebSocket Connection Handler

- [x] 4.1 On connect, read current state under the mutex and send a `snapshot` event with all sessions
- [x] 4.2 Subscribe to the broadcast channel (`sender.subscribe()`) and loop, forwarding each `StateEvent` as a JSON WebSocket text message
- [x] 4.3 Handle `broadcast::error::RecvError::Lagged` by sending a fresh `snapshot` event
- [x] 4.4 Handle client disconnect (stream returns `None` or close frame) by breaking the loop and cleaning up
- [x] 4.5 Ignore any incoming text/binary messages from the client (read-only stream)

## 5. Wire Up API Key for WebSocket Auth

- [x] 5.1 Pass the API key into the `/ws` handler — either via axum `Extension` or by including it in the router state
- [x] 5.2 Ensure `build_authenticated_router` wires the API key accessible to the `/ws` route

## 6. Tests

- [x] 6.1 Write a test that connects to `/ws` without a token and asserts 401 response
- [x] 6.2 Write a test that connects to `/ws` with an invalid token and asserts 401 response
- [x] 6.3 Write a test that connects to `/ws` with a valid token, asserts successful upgrade, and receives a `snapshot` event
- [x] 6.4 Write a test that adds a session via HTTP and asserts the WebSocket client receives a `session_added` event
- [x] 6.5 Write a test that removes a session and asserts the WebSocket client receives a `session_removed` event
- [x] 6.6 Write a test that updates session state and asserts the WebSocket client receives a `state_changed` event
- [x] 6.7 Write a test that attempts `/ws` when bind address is 0.0.0.0 and asserts 403 Forbidden response
- [x] 6.8 Write a test that `/ws` works when bind address is 127.0.0.1 (loopback allowed)
