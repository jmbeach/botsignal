## Context

Sessions discovered at daemon startup via process scanning currently get `null` state because no hook events have been received. The daemon already parses transcript JSONL files to extract `permissionMode` (in `process_discovery.rs:parse_permission_mode()`). Sessions also lack any notion of when their state last changed, making it hard to sort or prioritize in the UI.

The JSONL transcript format contains typed entries: `user`, `assistant`, `system`, `file-history-snapshot`, etc. Assistant entries include a `stop_reason` field. Tool use entries appear within assistant messages.

## Goals / Non-Goals

**Goals:**
- Infer session state (`idle`, `active`, `waiting_for_user`, `waiting_for_permission`) from transcript JSONL content at startup
- Add `last_updated` timestamp to session data model
- Expose `last_updated` in API responses and WebSocket events

**Non-Goals:**
- Continuously watching/tailing transcript files for state changes (hooks handle ongoing state)
- Parsing full transcript content beyond what's needed for state inference
- Changing existing hook-based state transition logic

## Decisions

### 1. State inference from last transcript entries

Read the last few JSONL entries from the transcript file to determine state. The logic:

1. **idle**: Last entry is an `assistant` message with `stop_reason: "end_turn"` — Claude finished responding and is waiting for user input
2. **waiting_for_permission**: Last entry contains a tool use with `AskPermission` or the message type indicates a `PreToolUse` hook fired (look for tool use blocks without corresponding results)
3. **waiting_for_user**: Last entry is a tool use of `AskUserQuestion` type
4. **active**: Last entry is a `user` message, or an `assistant` message without `stop_reason: "end_turn"` (still streaming/processing)

**Rationale**: Reading from the end of the file is efficient (no need to parse the entire transcript). The last few entries give enough signal to infer state accurately.

**Alternative considered**: Watching file modification times only — too imprecise, can't distinguish idle from waiting.

### 2. Read last N lines efficiently

Use a reverse-read approach: seek to end of file, read backwards to find the last few complete JSON lines. This avoids loading potentially large transcript files into memory.

**Rationale**: Transcripts can grow large during long sessions. Reading from the end is O(1) relative to file size.

### 3. `last_updated` field as `Option<DateTime<Utc>>`

Add `last_updated: Option<DateTime<Utc>>` to the `Session` struct. At discovery, set it to the transcript file's filesystem `mtime`. On each hook event (`/notify`, `/state-update`, `/session-add`), update it to `Utc::now()`.

**Rationale**: `mtime` is a reasonable proxy for "last activity" at discovery time since Claude writes to the transcript as it works. Using `Option` handles edge cases where mtime can't be read.

### 4. Integrate into existing `discover_sessions` flow

Add state inference as a step in `process_discovery::discover_sessions()`, right after `parse_permission_mode()`. Both read the same JSONL file, so they can share the file read or at minimum the same pattern of line-by-line parsing from the end.

**Rationale**: Keeps discovery logic cohesive in one module. Avoids a second pass over the same files.

## Risks / Trade-offs

- **[Stale transcript]** → If a Claude process is running but hasn't written to the transcript recently, the inferred state may be wrong. Mitigated by hook events correcting state shortly after startup.
- **[Large files]** → Transcripts can be very large. Mitigated by reading only from the end of the file.
- **[Ambiguous entries]** → Some JSONL entry patterns may not cleanly map to a state. Mitigated by falling back to `active` (safer assumption for a running process) rather than `null`.
- **[Clock skew for mtime]** → File mtime depends on filesystem clock. Low risk for single-machine use case.
