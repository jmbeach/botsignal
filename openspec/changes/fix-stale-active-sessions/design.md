## Context

The state poller (`state_poller.rs`) runs every 5 seconds and re-infers session state from the transcript JSONL file only when the file's `mtime` has changed since `last_updated`. The inference function (`infer_session_state` in `process_discovery.rs`) determines state purely from the last meaningful JSONL entry's type — it has no concept of time. This means a session whose last entry is a user message (type "user") will be inferred as "active" forever, even if that entry is hours old, because:

1. The file isn't being written to (so mtime doesn't change, and the poller skips re-evaluation)
2. Even if re-evaluated, the inference function ignores the entry's timestamp

This commonly happens when a Claude process dies mid-turn or the user types something and then walks away without Claude responding.

## Goals / Non-Goals

**Goals:**
- Sessions with no transcript activity for longer than a configurable threshold are marked `idle`
- The staleness threshold is configurable via `settings.toml` with a sensible default (5 minutes)
- The state poller detects stale sessions even when the transcript file's mtime hasn't changed

**Non-Goals:**
- Changing how the reaper works (it handles dead processes, not stale state)
- Adding new session states beyond the existing set
- Changing behavior for sessions that receive fresh hooks (those already update state correctly)

## Decisions

### Decision 1: Staleness check in the state poller, not in `infer_session_state`

**Choice:** Add timestamp-based staleness logic to `check_transcripts()` in `state_poller.rs` rather than modifying `infer_session_state()`.

**Rationale:** `infer_session_state()` is a pure content-based function — it reads the transcript and determines what state the content implies. Adding "current wall-clock time" as an input would mix concerns. Instead, the state poller already has access to `last_updated` timestamps and can compare them against `now`. If a session's `last_updated` (or transcript mtime) is older than the staleness threshold AND the current state is `active`, the poller should force the state to `idle`.

**Alternative considered:** Passing `now` into `infer_session_state()` and reading the timestamp from the last JSONL entry. Rejected because: (a) couples the inference function to wall-clock time, (b) the JSONL timestamp may not exist in all entries, (c) the poller already has the mtime which is a reliable proxy.

### Decision 2: Use transcript mtime (not JSONL entry timestamp) for staleness

**Choice:** Compare the transcript file's mtime against the current time to determine staleness.

**Rationale:** The file mtime is already available from the `stat()` call in `check_transcripts()`. It reliably reflects the last write to the file. JSONL entry timestamps could be missing or malformed. This avoids adding a second file read just to extract a timestamp.

### Decision 3: Configurable threshold via `settings.toml`

**Choice:** Add a `stale_session_timeout_secs` field to `Settings` with a default of 300 (5 minutes).

**Rationale:** Different users may have different expectations. 5 minutes is long enough to avoid false positives during normal tool execution pauses, but short enough to catch genuinely abandoned sessions. Putting it in `settings.toml` is consistent with existing configuration patterns (port, bind, sound).

### Decision 4: Poller checks all sessions every cycle, not just those with changed mtime

**Choice:** After the existing mtime-based check, add a second pass that checks for stale `active` sessions regardless of mtime changes.

**Rationale:** The current optimization (skip if mtime unchanged) is correct for content-based inference. But staleness is time-based — a session that was correctly `active` 5 minutes ago is now stale. The second pass only needs to compare timestamps (no file I/O), so it's cheap.

## Risks / Trade-offs

- **[Risk] False positives during long tool executions** — A session running a very long tool (e.g., a 10-minute build) won't write to the transcript, potentially triggering the staleness timeout. → Mitigation: 5-minute default is generous; users can increase it. Also, tool execution typically produces streaming assistant entries that keep the file fresh.

- **[Risk] Settings file not reloaded at runtime** — If the threshold is only read at startup, changing it requires restarting the daemon. → Mitigation: Acceptable for v1. Settings are already read once at startup for other values.

- **[Trade-off] mtime vs JSONL timestamp** — mtime could be affected by file system operations (backup tools, editors). → Acceptable: the transcript files are only written by Claude Code processes, and false staleness just means briefly showing "idle" until the next write.
