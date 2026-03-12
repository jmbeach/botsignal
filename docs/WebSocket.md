# WebSocket API

The daemon exposes a WebSocket endpoint for real-time state streaming. Frontend clients can connect to receive instant updates whenever sessions are added, removed, or change state — no polling required.

## Connecting

```
ws://127.0.0.1:3456/ws?token=<API_KEY>
```

The API key is the same Bearer token used for REST endpoints, passed as a query parameter since browser WebSocket APIs cannot set custom headers.

### Security Restrictions

The WebSocket endpoint is **only available on loopback addresses** (`127.0.0.1` or `::1`). If the daemon is bound to a non-loopback address (e.g., `0.0.0.0`), the endpoint returns `403 Forbidden`. This prevents the auth token from being exposed to network packet sniffers.

### Authentication

| Scenario | Response |
|----------|----------|
| Missing `token` query parameter | `401 Unauthorized` |
| Invalid token | `401 Unauthorized` |
| Valid token on loopback | WebSocket upgrade accepted |
| Valid token on non-loopback | `403 Forbidden` |

### Example (JavaScript)

```javascript
const ws = new WebSocket('ws://127.0.0.1:3456/ws?token=YOUR_API_KEY');

ws.onmessage = (event) => {
  const msg = JSON.parse(event.data);
  console.log(msg.event, msg.data);
};
```

### Example (curl/websocat)

```bash
websocat ws://127.0.0.1:3456/ws?token=YOUR_API_KEY
```

---

## Event Format

All messages are JSON with an `event` field and a `data` field:

```json
{
  "event": "<event_type>",
  "data": { ... }
}
```

---

## Events

### `snapshot`

Sent immediately after connection. Contains the full current state.

```json
{
  "event": "snapshot",
  "data": {
    "claudes": [
      {
        "session_id": "abc-123",
        "transcript_path": "/home/user/.claude/sessions/abc-123.jsonl",
        "cwd": "/home/user/project",
        "permission_mode": "default",
        "tmux_pane": "%3",
        "terminal_app": "Ghostty",
        "current_state": "active"
      }
    ]
  }
}
```

Also sent when the client falls behind on messages (lag recovery).

### `session_added`

Sent when a new session is registered via `POST /session-add`.

```json
{
  "event": "session_added",
  "data": {
    "session": {
      "session_id": "abc-123",
      "transcript_path": "/home/user/.claude/sessions/abc-123.jsonl",
      "cwd": "/home/user/project",
      "permission_mode": "default",
      "tmux_pane": "%3",
      "terminal_app": null,
      "current_state": "active"
    }
  }
}
```

### `session_removed`

Sent when a session is removed via `POST /session-remove` or reaped by the stale session reaper.

```json
{
  "event": "session_removed",
  "data": {
    "session_id": "abc-123"
  }
}
```

### `state_changed`

Sent when a session's state is updated via `POST /state-update` or as a side effect of `POST /notify`.

```json
{
  "event": "state_changed",
  "data": {
    "session_id": "abc-123",
    "state": "idle"
  }
}
```

Valid states: `active`, `idle`, `waiting_for_user`, `waiting_for_permission`.

---

## Connection Behavior

- **Read-only**: The WebSocket is a one-way stream from server to client. Messages sent by the client are ignored.
- **Ping/pong**: The server responds to WebSocket ping frames to maintain the connection.
- **Lag recovery**: If the client falls behind on messages, the server sends a fresh `snapshot` event instead of the missed individual events.
- **Disconnect**: When the client disconnects, the server releases all associated resources.
