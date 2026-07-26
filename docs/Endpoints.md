# Claw REST API Endpoints

The daemon listens on `127.0.0.1:3456` by default (configurable via `BOTSIGNAL_PORT`).

---

## POST /session-add

Register or update a Claude session.

If a session with the same `session_id` already exists, its metadata is replaced (upsert behavior).

### Request Body

| Field             | Type     | Required | Description                                      |
|-------------------|----------|----------|--------------------------------------------------|
| `session_id`      | `string` | yes      | Unique identifier for the Claude session.        |
| `transcript_path` | `string` | no       | Filesystem path to the session transcript.       |
| `cwd`             | `string` | no       | Working directory of the Claude session.          |
| `permission_mode` | `string` | no       | Permission mode the session is running under.     |
| `tmux_pane`       | `string` | no       | Tmux pane ID where the session is running.        |

The session's `current_state` is automatically set to `"active"` when added via this endpoint.

### Response

| Status | Body |
|--------|------|
| `200 OK` | *(empty)* |

### Example Request

```bash
curl -X POST http://127.0.0.1:3456/session-add \
  -H "Content-Type: application/json" \
  -d '{
    "session_id": "abc-123",
    "transcript_path": "/home/user/.claude/sessions/abc-123.jsonl",
    "cwd": "/home/user/project",
    "permission_mode": "default",
    "tmux_pane": "%3"
  }'
```

### Example Response

```
HTTP/1.1 200 OK
```

*(empty body)*

---

## GET /sessions/:session_id/messages-since-state-change

Return the raw transcript JSONL entries for a session from its `prev_state_change_message_uuid` anchor (exclusive) through end-of-file, with no upper cutoff. This lets a client fetch everything that happened around and after the most recent state transition, including the message that triggered it and any entries appended afterward.

Each session tracks two anchors, both updated atomically with `current_state` on every real transition (via `/notify`, `/state-update`, or the state-poller's inference loop): `last_state_change_message_uuid` (the transcript tail at the most recent transition) and `prev_state_change_message_uuid` (the value `last_state_change_message_uuid` held before that transition). This endpoint reads from `prev_state_change_message_uuid`.

### Request Body

None.

### Response

| Status          | Body                                       |
|-----------------|---------------------------------------------|
| `200 OK`        | JSON object (see schema below)             |
| `404 Not Found` | Session with given `session_id` not found  |

#### Response Body Schema

```json
{
  "session_id": "string",
  "anchor_uuid": "string | null",
  "anchor_found": "boolean",
  "messages": ["object"]
}
```

| Field          | Type            | Description                                                                                     |
|----------------|-----------------|---------------------------------------------------------------------------------------------------|
| `session_id`   | `string`        | Unique identifier for the session.                                                                |
| `anchor_uuid`  | `string\|null`  | The `prev_state_change_message_uuid` used to resolve the window, or `null` if none is recorded.  |
| `anchor_found` | `boolean`       | Whether `anchor_uuid` was located in the transcript. `false` if there is no anchor, the anchor isn't in the transcript, or the transcript is missing/unreadable. |
| `messages`     | `array<object>` | Raw JSONL entries from the transcript. Empty when `anchor_found` is `false` and an anchor was expected but not located, or the transcript couldn't be read; contains every entry when there's no anchor yet; contains every entry after the anchor when found. |

### Example Request

```bash
curl http://127.0.0.1:3456/sessions/abc-123/messages-since-state-change
```

### Example Response

```json
{
  "session_id": "abc-123",
  "anchor_uuid": "9f2c1e3a-...-uuid",
  "anchor_found": true,
  "messages": [
    { "uuid": "...", "type": "assistant", "role": "assistant" },
    { "type": "system", "subtype": "away_summary" }
  ]
}
```

When the session is unknown:

```
HTTP/1.1 404 Not Found
```

---

## POST /session-remove

Remove a tracked Claude session. The operation is idempotent -- removing a session that does not exist still returns `200 OK`.

### Request Body

| Field        | Type     | Required | Description                               |
|--------------|----------|----------|-------------------------------------------|
| `session_id` | `string` | yes      | Unique identifier of the session to remove. |

### Response

| Status | Body |
|--------|------|
| `200 OK` | *(empty)* |

### Example Request

```bash
curl -X POST http://127.0.0.1:3456/session-remove \
  -H "Content-Type: application/json" \
  -d '{
    "session_id": "abc-123"
  }'
```

### Example Response

```
HTTP/1.1 200 OK
```

*(empty body)*

---

## GET /status

Return all currently tracked Claude sessions.

### Request Body

None.

### Response

| Status | Body |
|--------|------|
| `200 OK` | JSON object (see schema below) |

#### Response Body Schema

```json
{
  "claudes": [
    {
      "session_id": "string",
      "transcript_path": "string | null",
      "cwd": "string | null",
      "permission_mode": "string | null",
      "tmux_pane": "string | null",
      "current_state": "string | null"
    }
  ]
}
```

| Field                        | Type            | Description                                      |
|------------------------------|-----------------|--------------------------------------------------|
| `claudes`                    | `array`         | List of active session objects.                   |
| `claudes[].session_id`       | `string`        | Unique identifier for the session.                |
| `claudes[].transcript_path`  | `string\|null`  | Filesystem path to the session transcript.        |
| `claudes[].cwd`              | `string\|null`  | Working directory of the Claude session.           |
| `claudes[].permission_mode`  | `string\|null`  | Permission mode the session is running under.      |
| `claudes[].tmux_pane`        | `string\|null`  | Tmux pane ID where the session is running.         |
| `claudes[].current_state`    | `string\|null`  | Last-known activity state of the session. One of `active`, `idle`, `waiting_for_user`, `waiting_for_permission`, or `null` (unknown). |

### Example Request

```bash
curl http://127.0.0.1:3456/status
```

### Example Response

```json
{
  "claudes": [
    {
      "session_id": "abc-123",
      "transcript_path": "/home/user/.claude/sessions/abc-123.jsonl",
      "cwd": "/home/user/project",
      "permission_mode": "default",
      "tmux_pane": "%3",
      "current_state": "active"
    },
    {
      "session_id": "def-456",
      "transcript_path": null,
      "cwd": "/home/user/other-project",
      "permission_mode": null,
      "tmux_pane": "%5",
      "current_state": null
    }
  ]
}
```

When no sessions are tracked:

```json
{
  "claudes": []
}
```

---

## POST /notify

Send a macOS notification for a Claude session. Optionally resolves tmux context to include a subtitle with the tmux session and window name. Also used for Stop hook events -- the CLI detects Stop payloads (via `hook_event_name: "Stop"`) and maps them to a notification with title "Claude finished" and the `last_assistant_message` as the body.

### Request Body

| Field               | Type     | Required | Description                                           |
|---------------------|----------|----------|-------------------------------------------------------|
| `session_id`        | `string` | yes      | Unique identifier for the Claude session.             |
| `message`           | `string` | yes      | Notification body text.                               |
| `title`             | `string` | yes      | Notification title.                                   |
| `notification_type` | `string` | no       | Optional classification of the notification.          |
| `tmux_pane`         | `string` | no       | Tmux pane ID used to resolve session/window context.  |

### Response

| Status           | Body                                        |
|------------------|---------------------------------------------|
| `200 OK`         | JSON object with resolved subtitle (if any) |
| `422 Unprocessable Entity` | Missing or invalid required fields |

#### Response Body Schema

```json
{
  "subtitle": "string | null"
}
```

| Field      | Type           | Description                                                                 |
|------------|----------------|-----------------------------------------------------------------------------|
| `subtitle` | `string\|null` | Resolved tmux context subtitle (e.g. `"main [editor]"`), or null if unavailable. |

### Example Request

```bash
curl -X POST http://127.0.0.1:3456/notify \
  -H "Content-Type: application/json" \
  -d '{
    "session_id": "abc-123",
    "message": "Task complete",
    "title": "Claude Code",
    "notification_type": "completion",
    "tmux_pane": "%3"
  }'
```

### Example Response

```json
{
  "subtitle": "main [editor]"
}
```

When no tmux pane is provided or context cannot be resolved:

```json
{
  "subtitle": null
}
```

Additionally, `POST /notify` updates the session's `current_state` based on `notification_type`:
- `"stop"` sets state to `"idle"`
- Permission-related types set state to `"waiting_for_permission"`
- Other types set state to `"waiting_for_user"`

---

## POST /state-update

Explicitly set the current activity state of a session.

### Request Body

| Field        | Type     | Required | Description                                                        |
|--------------|----------|----------|--------------------------------------------------------------------|
| `session_id` | `string` | yes      | Unique identifier of the session to update.                        |
| `state`      | `string` | yes      | New state value (`active`, `idle`, `waiting_for_user`, `waiting_for_permission`). |

### Response

| Status           | Body                                   |
|------------------|----------------------------------------|
| `200 OK`         | *(empty)*                              |
| `404 Not Found`  | Session with given `session_id` not found |

### Example Request

```bash
curl -X POST http://127.0.0.1:3456/state-update \
  -H "Content-Type: application/json" \
  -d '{
    "session_id": "abc-123",
    "state": "active"
  }'
```

### Example Response

```
HTTP/1.1 200 OK
```

*(empty body)*
