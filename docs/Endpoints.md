# Claw REST API Endpoints

The daemon listens on `127.0.0.1:3456` by default (configurable via `CLAUDEWATCH_PORT`).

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
      "tmux_pane": "string | null"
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
      "tmux_pane": "%3"
    },
    {
      "session_id": "def-456",
      "transcript_path": null,
      "cwd": "/home/user/other-project",
      "permission_mode": null,
      "tmux_pane": "%5"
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

