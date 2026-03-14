## Context

The `/status` endpoint returns session metadata (session_id, current_state, cwd, etc.) but no transcript content. Users monitoring sessions want to see what's actually happening without reading `.jsonl` files directly. Each session's `transcript_path` points to a `.jsonl` file in `~/.claude/projects/`.

## Goals / Non-Goals

**Goals:**
- Add a `last_lines` field to `Session` containing the last 5 parsed JSON lines from the transcript
- Include `last_lines` in `/status` responses and WebSocket snapshot/session_added events
- Keep the implementation simple—read from disk on demand

**Non-Goals:**
- Caching or indexing transcript content in memory
- Streaming transcript updates as individual WebSocket events
- Configurable line count (hardcoded to 5 for now)
- Filtering or transforming the JSON line content

## Decisions

### Read transcript tail on demand vs. caching in State

**Decision**: Read from disk when building responses, not cached in `State`.

**Rationale**: Transcript files change frequently as Claude works. Caching would require invalidation logic and memory overhead. Reading the last 5 lines of a file is fast (seek to end, read backwards). Sessions are typically few (1-10), so the I/O cost per status request is negligible.

**Alternative considered**: Store lines in `Session` and update on state changes. Rejected because it couples transcript I/O to every state mutation and increases lock hold time.

### Use `serde_json::Value` for line content

**Decision**: Store lines as `Vec<serde_json::Value>` rather than raw strings.

**Rationale**: The transcript files contain JSON lines. Parsing them ensures valid JSON is returned to clients and allows the response to be a proper nested JSON structure rather than escaped strings. Invalid lines are skipped.

### Read strategy: reverse line reading

**Decision**: Read the file, take the last 5 valid JSON lines.

**Rationale**: Transcript files can be large. Reading the entire file and taking the tail is acceptable for typical sizes. If performance becomes an issue, a reverse-read approach can be added later.

### Populate `last_lines` in the `Session` struct as `Option`

**Decision**: Add `last_lines: Option<Vec<serde_json::Value>>` to `Session`, defaulting to `None`.

**Rationale**: When sessions are stored in state (session-add, process discovery), `last_lines` is `None`. It's populated only when building status/snapshot responses. This avoids storing transcript content in memory and keeps the Session struct backward-compatible for deserialization.

## Risks / Trade-offs

- **File I/O on every status request** → Acceptable for typical workloads (few sessions, small tail reads). If many clients poll `/status` rapidly, this could add latency. Mitigation: future caching layer if needed.
- **Transcript file may not exist or be unreadable** → Return `last_lines: null` for that session. No error propagation to the client.
- **Large transcript files** → Reading entire file to get last 5 lines is O(n). Mitigation: for v1 this is fine; can optimize with reverse reading later.
