## Why

Frontend clients (dashboards, web UIs) currently must poll `GET /status` to learn about session changes. This is inefficient and introduces latency between state changes and UI updates. A WebSocket endpoint enables real-time, push-based state streaming so frontends receive updates instantly whenever sessions are added, removed, or change state.

## What Changes

- Add a WebSocket endpoint (`/ws`) that streams state updates to connected clients in real time
- Reuse the existing Bearer token authentication mechanism for WebSocket connections (token passed as a query parameter since WebSocket handshakes cannot carry custom headers)
- Introduce a broadcast channel that fires whenever internal state mutates (session add/remove, state update, notify)
- Each connected WebSocket client receives JSON messages with the full current state on connect and diffs/events on subsequent changes

## Capabilities

### New Capabilities
- `websocket-streaming`: WebSocket endpoint that authenticates clients and pushes real-time state change events
- `state-change-broadcast`: Internal broadcast mechanism that emits events when `State` is mutated, decoupling state changes from delivery

### Modified Capabilities
- `session-state`: State mutation paths (session-add, session-remove, state-update, notify) must emit broadcast events after modifying state

## Impact

- **Code**: New WebSocket handler in `routes.rs`, broadcast channel wiring in `models.rs` and `lib.rs`, new dependency on `tokio-tungstenite` (or axum's built-in WebSocket support via `axum::extract::ws`)
- **Dependencies**: Add `axum` WebSocket feature flag (already included in axum 0.8) — no new crate needed since axum has built-in WebSocket support
- **APIs**: New `GET /ws?token=<bearer_token>` endpoint. Existing HTTP endpoints unchanged.
- **Security**: Token exposed in query string for WebSocket upgrade; same auth model as existing Bearer token but via URL parameter. WebSocket endpoint is restricted to loopback interfaces only (127.0.0.1 / ::1) — requests to `/ws` when the daemon is bound to 0.0.0.0 or a non-loopback address are rejected with an error
