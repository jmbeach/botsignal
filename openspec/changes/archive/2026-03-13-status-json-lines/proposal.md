## Why

The `/status` endpoint and WebSocket `/ws` stream currently return session metadata but no transcript content. Users monitoring Claude sessions need visibility into what's actually happening—the last few JSON lines from each session's transcript provide that context without requiring them to read the full `.jsonl` files themselves.

## What Changes

- Add a `last_lines` field to each `Session` in the `/status` response, containing the last 5 JSON lines from that session's transcript file.
- Include the same `last_lines` data in WebSocket snapshot and session_added events.
- Read transcript `.jsonl` files on demand when building status responses.

## Capabilities

### New Capabilities
- `transcript-tail`: Reading and returning the last N JSON lines from session transcript files in status responses.

### Modified Capabilities
- `session-management`: Session model gains a `last_lines` field populated from transcript data.
- `websocket-streaming`: Snapshot and session_added events include `last_lines` for each session.

## Impact

- **Code**: `models.rs` (Session struct), `routes.rs` (status handler, ws_handler), `process_discovery.rs` (transcript reading utilities)
- **APIs**: `/status` response shape changes (additive—new field), WebSocket event payloads change (additive)
- **Performance**: File I/O added to status requests; reading tail of `.jsonl` files should be fast for typical transcript sizes
