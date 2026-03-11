## Context

Claudewatch discovers pre-existing Claude sessions at startup by scanning running processes and matching them to transcript `.jsonl` files in `~/.claude/projects/`. Currently, only file metadata (path, modification time) is used — file contents are never read. This means `permission_mode` is always `None` for discovered sessions.

Claude Code transcript files are JSONL format where each line is a JSON object with a `type` field. Entries with `type: "user"` contain a `permissionMode` field (e.g., `"default"`, `"acceptEdits"`, `"bypassPermissions"`). The permission mode can change mid-session, so the most recent `user` entry reflects the current mode.

## Goals / Non-Goals

**Goals:**
- Extract `permissionMode` from transcript files during process discovery
- Use the most recent value since permission mode can change mid-session
- Read efficiently to minimize startup time impact

**Non-Goals:**
- Watching transcript files for real-time permission mode changes after initial discovery
- Parsing other fields from transcript content (beyond `permissionMode`)
- Validating permission mode values against an enum (treat as opaque string)

## Decisions

### 1. Read the entire file and take the last `permissionMode` value

**Decision**: Read the transcript file line by line, tracking the last seen `permissionMode` from `user`-type entries.

**Alternatives considered**:
- *Read file in reverse (tail)*: More complex to implement correctly with JSONL (partial line boundaries). Rust's `BufReader` doesn't natively support reverse reading. The added complexity isn't justified since transcript files are typically small (hundreds of lines, not millions).
- *Read only the first entry*: Simpler but incorrect — permission mode can change mid-session.

**Rationale**: Transcript files are small enough (largest observed: ~600 lines) that reading the full file is fast. A streaming line-by-line approach with `BufReader` keeps memory usage minimal.

### 2. Add a `parse_permission_mode` function in `process_discovery.rs`

**Decision**: Add the parsing logic directly in `process_discovery.rs` rather than creating a separate module.

**Rationale**: This is a single-purpose function used only during discovery. A separate module would be over-engineering for one function. If transcript parsing grows in scope later, it can be extracted then.

### 3. Parse inline with serde_json::Value

**Decision**: Parse each line as `serde_json::Value` and extract fields dynamically rather than defining a full transcript entry struct.

**Rationale**: We only need two fields (`type` and `permissionMode`). A dedicated struct would need to handle many optional fields across different entry types. Using `Value` keeps it simple and resilient to transcript format changes.

## Risks / Trade-offs

- **[Risk] Transcript file I/O during startup** → Files are small and read sequentially. Impact is negligible (milliseconds per file). If this ever becomes a concern, we could parallelize reads with `tokio::spawn`.
- **[Risk] Transcript format changes** → Using `serde_json::Value` with optional field access means unrecognized formats are silently skipped. The function returns `None` if no `permissionMode` is found, which is the current behavior anyway.
- **[Trade-off] No live updates** → Permission mode is only read at discovery time. If a user changes permission mode mid-session after discovery, the stored value becomes stale. This is acceptable because hook-based session adds (the primary path) already pass `permission_mode` from the payload.
