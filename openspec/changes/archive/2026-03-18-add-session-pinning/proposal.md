## Why

Users need the ability to pin important sessions so they remain visually prominent and are not lost among other sessions. Pinning is a lightweight metadata flag on a session — it doesn't change behavior, just marks the session as pinned for UI consumption.

## What Changes

- Add a `pinned` boolean field to the `Session` struct (defaults to `false`)
- Add a `POST /pin` endpoint that sets `pinned: true` for a given session
- Add a `POST /unpin` endpoint that sets `pinned: false` for a given session
- The `GET /status` response will include the `pinned` field for each session
- A `StateChanged` broadcast event is emitted when pin status changes so WebSocket clients are notified

## Capabilities

### New Capabilities
- `session-pinning`: Ability to pin/unpin sessions via API and expose pin state in status/WebSocket responses

### Modified Capabilities
- `session-state`: The `Session` model gains a `pinned` field, which is included in status and broadcast responses

## Impact

- `src/models.rs`: `Session` struct gets a new `pinned: bool` field
- `src/routes.rs`: New `/pin` and `/unpin` route handlers
- `src/lib.rs`: Register new routes
- WebSocket clients will see the `pinned` field in session data
- No breaking changes — `pinned` defaults to `false` via `serde(default)`
