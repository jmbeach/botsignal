## Context

Claudewatch is a Rust daemon (axum + tokio) that tracks Claude Code sessions. State is held in `Arc<Mutex<State>>` containing a `HashMap<String, Session>`. Four HTTP routes mutate state: `session-add`, `session-remove`, `state-update`, and `notify`. Frontends currently poll `GET /status` to read session state.

The existing auth model uses a Bearer token validated via axum middleware. WebSocket upgrade requests cannot carry custom HTTP headers from browser clients, so the token must travel via query parameter.

## Goals / Non-Goals

**Goals:**
- Real-time state streaming to frontend clients via WebSocket
- Authenticate WebSocket connections using the existing API key
- Push state change events to all connected clients whenever internal state mutates
- Initial snapshot on connect so clients don't need a separate HTTP call

**Non-Goals:**
- Client-to-server commands over WebSocket (read-only stream)
- Per-session subscriptions or filtering (all clients get all events)
- WebSocket compression or binary framing
- Replacing the existing HTTP API

## Decisions

### 1. Use axum's built-in WebSocket support

**Decision**: Use `axum::extract::ws` (WebSocketUpgrade) rather than adding `tokio-tungstenite` directly.

**Rationale**: axum 0.8 includes WebSocket support out of the box. This avoids a new dependency, integrates naturally with the existing router, and handles the HTTP upgrade handshake automatically.

**Alternative considered**: Raw `tokio-tungstenite` — more control but unnecessary complexity given axum's abstraction.

### 2. Token via query parameter for auth

**Decision**: Accept the Bearer token as `?token=<key>` on the `/ws` endpoint.

**Rationale**: Browser WebSocket APIs (`new WebSocket(url)`) cannot set custom headers. Query parameters are the standard pattern for WebSocket auth. The token is already stored in the settings file, so there's no new secret management.

**Alternative considered**: Cookie-based auth — adds session management complexity that doesn't fit this daemon's model.

### 3. Tokio broadcast channel for state change fan-out

**Decision**: Add a `tokio::sync::broadcast::Sender<StateEvent>` to `State`. Each mutation point sends an event after modifying state. Each WebSocket handler subscribes via `sender.subscribe()`.

**Rationale**: `broadcast` is a natural fit — multiple producers (any route that mutates state), multiple consumers (WebSocket connections). Missed messages (when a receiver is slow) are acceptable since we can send a full snapshot as recovery.

**Alternative considered**: `tokio::sync::watch` — only holds the latest value, loses individual events. `mpsc` — single consumer, doesn't fan out.

### 4. Event format: typed JSON events

**Decision**: Send JSON messages with an `event` field discriminator:

```json
{"event": "snapshot", "data": {"claudes": [...]}}
{"event": "session_added", "data": {"session": {...}}}
{"event": "session_removed", "data": {"session_id": "..."}}
{"event": "state_changed", "data": {"session_id": "...", "state": "active"}}
```

**Rationale**: Typed events let frontends handle updates efficiently (e.g., patch a single session rather than replacing the full list). The `snapshot` event on initial connect provides a complete baseline.

### 5. WebSocket route outside auth middleware

**Decision**: The `/ws` route handles its own auth (extracting and validating the query param) rather than going through the existing `auth_middleware`.

**Rationale**: The auth middleware expects a `Bearer` header, which WebSocket clients can't provide. The `/ws` handler validates the token from the query string before accepting the upgrade.

### 6. Loopback-only restriction for WebSocket

**Decision**: The `/ws` endpoint is only available when the daemon is bound to a loopback address (`127.0.0.1` or `::1`). If the bind address is anything else (e.g., `0.0.0.0`), the endpoint returns `403 Forbidden` with an error message explaining that WebSocket is only supported on loopback.

**Rationale**: WebSocket uses `ws://` (unencrypted) and the auth token is passed in the URL query string. On loopback, traffic never leaves the machine so sniffing is not a concern. Exposing `ws://` on a network interface would leak the token to packet sniffers. Rather than adding TLS complexity, we simply disallow it on non-loopback interfaces.

**Alternative considered**: Adding optional WSS/TLS support — significantly increases complexity (certificate management, dependencies) for a use case that doesn't exist yet. Can be added later if needed.

## Risks / Trade-offs

- **[Token in URL]** → Query-string tokens may appear in server logs or browser history. Mitigation: this is a local daemon (loopback-only for WebSocket), and the token is already readable from the settings file. The loopback restriction ensures the token cannot be sniffed on the network.

- **[Broadcast channel lag]** → If a WebSocket client is too slow, `broadcast::Receiver` returns `Lagged`. Mitigation: on lag, send a fresh `snapshot` event so the client recovers full state.

- **[Mutex contention]** → WebSocket handlers need to read state under the existing `Mutex<State>`. Mitigation: reads are fast (clone the sessions HashMap), and the lock is held only briefly. No architectural change needed.

- **[No graceful per-connection shutdown]** → If the server shuts down, WebSocket connections drop. Mitigation: acceptable for a local dev tool; clients can reconnect.
