## ADDED Requirements

### Requirement: WebSocket endpoint
The system SHALL expose a `GET /ws` endpoint that upgrades HTTP connections to WebSocket, but only when the daemon is bound to a loopback address.

#### Scenario: Successful WebSocket upgrade
- **WHEN** a client sends a WebSocket upgrade request to `GET /ws?token=<valid_api_key>` and the daemon is bound to a loopback address (127.0.0.1 or ::1)
- **THEN** the server SHALL accept the upgrade and establish a WebSocket connection

#### Scenario: Missing token rejected
- **WHEN** a client sends a WebSocket upgrade request to `GET /ws` without a `token` query parameter
- **THEN** the server SHALL respond with HTTP 401 Unauthorized and NOT upgrade the connection

#### Scenario: Invalid token rejected
- **WHEN** a client sends a WebSocket upgrade request to `GET /ws?token=<invalid_token>`
- **THEN** the server SHALL respond with HTTP 401 Unauthorized and NOT upgrade the connection

### Requirement: Loopback-only restriction
The system SHALL reject WebSocket connections when the daemon is bound to a non-loopback address to prevent token exposure via packet sniffing.

#### Scenario: Non-loopback bind address rejected
- **WHEN** a client sends a WebSocket upgrade request to `GET /ws` and the daemon is bound to a non-loopback address (e.g., 0.0.0.0 or a LAN IP)
- **THEN** the server SHALL respond with HTTP 403 Forbidden and a JSON error body explaining that WebSocket is only available on loopback interfaces
- **AND** the connection SHALL NOT be upgraded

#### Scenario: Loopback IPv6 allowed
- **WHEN** a client sends a WebSocket upgrade request and the daemon is bound to `::1`
- **THEN** the server SHALL treat this as a loopback address and allow the upgrade (subject to token validation)

### Requirement: Initial state snapshot
The system SHALL send a full state snapshot to each client immediately after a WebSocket connection is established, including the last 5 transcript lines for each session.

#### Scenario: Client receives snapshot on connect
- **WHEN** a WebSocket connection is established
- **THEN** the server SHALL send a JSON message with `{"event": "snapshot", "data": {"claudes": [...]}}` containing all current sessions
- **AND** each session in the snapshot SHALL include a `last_lines` field with up to 5 parsed JSON values from its transcript file, or `null` if unavailable

### Requirement: Real-time state event streaming
The system SHALL push state change events to all connected WebSocket clients whenever internal state is mutated. Session added events SHALL include `last_lines`.

#### Scenario: Session added event
- **WHEN** a session is added via `POST /session-add`
- **THEN** all connected WebSocket clients SHALL receive a JSON message with `{"event": "session_added", "data": {"session": {...}}}` containing the new session data including `last_lines`

#### Scenario: Session removed event
- **WHEN** a session is removed via `POST /session-remove`
- **THEN** all connected WebSocket clients SHALL receive a JSON message with `{"event": "session_removed", "data": {"session_id": "..."}}`

#### Scenario: State changed event
- **WHEN** a session's state is updated (via `POST /state-update`, `POST /notify`, or the reaper)
- **THEN** all connected WebSocket clients SHALL receive a JSON message with `{"event": "state_changed", "data": {"session_id": "...", "state": "..."}}`

### Requirement: Lag recovery
The system SHALL recover gracefully when a WebSocket client falls behind on messages.

#### Scenario: Slow client receives fresh snapshot
- **WHEN** a WebSocket client's receive buffer overflows (broadcast channel lag)
- **THEN** the server SHALL send a fresh `snapshot` event with the current full state instead of the missed individual events

### Requirement: Connection lifecycle
The system SHALL handle WebSocket connection lifecycle events cleanly.

#### Scenario: Client disconnect cleanup
- **WHEN** a WebSocket client disconnects (close frame or TCP drop)
- **THEN** the server SHALL stop sending events for that connection and release associated resources

#### Scenario: Server ignores client messages
- **WHEN** a connected WebSocket client sends a text or binary message to the server
- **THEN** the server SHALL ignore the message (the WebSocket is read-only for state streaming)

#### Scenario: Ping/pong keepalive
- **WHEN** a WebSocket connection is idle
- **THEN** the server SHALL respond to WebSocket ping frames with pong frames to maintain the connection
