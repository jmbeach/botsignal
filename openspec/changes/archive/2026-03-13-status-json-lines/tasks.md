## 1. Transcript Tail Reader

- [ ] 1.1 Add a `read_last_lines(transcript_path: &str, count: usize) -> Option<Vec<serde_json::Value>>` function that reads a `.jsonl` file and returns the last N valid JSON-parsed lines
- [ ] 1.2 Add unit tests for `read_last_lines`: file with >5 lines, <5 lines, missing file, invalid JSON lines, empty file

## 2. Session Model Update

- [ ] 2.1 Add `last_lines: Option<Vec<serde_json::Value>>` field to the `Session` struct with `#[serde(default, skip_serializing_if = "Option::is_none")]`

## 3. Status Endpoint

- [ ] 3.1 Update the `status` handler to populate `last_lines` for each session by calling `read_last_lines` with the session's `transcript_path` before returning the response
- [ ] 3.2 Add/update integration test for `/status` verifying `last_lines` is present in the response

## 4. WebSocket Streaming

- [ ] 4.1 Update the WebSocket snapshot builder to populate `last_lines` for each session before sending
- [ ] 4.2 Update the `SessionAdded` event handler to populate `last_lines` on the session before sending to WebSocket clients
