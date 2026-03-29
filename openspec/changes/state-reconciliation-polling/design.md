## Context

The state poller in `state_poller.rs` runs every 5 seconds using a three-phase approach (collect → check → apply) to detect state changes via transcript file mtime. The reaper in `reaper.rs` runs every 30 seconds and removes sessions whose `cwd` no longer matches any running Claude process.

Currently, the poller only re-infers `current_state` when the transcript mtime changes. Other cached session fields (`cwd`, `branch`, `terminal_app`, `tmux_pane`, etc.) are set once at registration or discovery and never reconciled. If reality diverges from the cache (e.g., user changes git branch, tmux pane is reassigned), the UI silently serves stale data.

The reaper already enumerates running Claude processes every 30 seconds. The state poller does not leverage this process information at all.

## Goals / Non-Goals

**Goals:**
- Detect discrepancies between cached session fields and actual system state during the polling cycle
- Automatically correct stale cached values and broadcast updates to WebSocket clients
- Keep the existing three-phase lock-minimizing architecture intact
- Reuse existing process enumeration infrastructure from the reaper

**Non-Goals:**
- Changing the polling interval (remains 5 seconds)
- Adding new session fields — only reconciling fields that already exist
- Replacing the reaper — the reaper handles session liveness/removal; reconciliation handles field drift on live sessions
- Reconciling `last_lines` — these are lazy-loaded on demand, not cached persistently

## Decisions

### 1. Add a reconciliation phase to the existing poller rather than a separate loop

**Choice:** Extend `poll_state_shared()` with a Phase 2b (reconcile) that runs alongside the existing transcript check, rather than spawning a new background task.

**Rationale:** A single poller avoids duplicate locking, simplifies reasoning about ordering, and keeps the system's polling architecture in one place. A separate loop would mean two independent tasks fighting over the same lock and potentially broadcasting conflicting updates.

**Alternative considered:** Separate reconciliation task on a longer interval (e.g., 30 seconds like the reaper). Rejected because stale field data should be corrected at the same frequency as state changes, and the overhead of process enumeration per cycle is minimal (typically <10 sessions).

### 2. Enumerate running processes once per poll cycle for reconciliation

**Choice:** Call `enumerate_claude_processes()` once at the start of each poll cycle (outside the lock) and use the result to reconcile `cwd` and process-derived fields.

**Rationale:** Process enumeration is I/O-bound but fast (~ms for typical session counts). Doing it per-cycle keeps cached data fresh. The reaper already calls this every 30 seconds, so the system is already proven to handle this cost.

**Alternative considered:** Share the reaper's process list with the poller. Rejected because the reaper runs on a different interval and the data would be up to 30 seconds stale, defeating the purpose.

### 3. Reconcile `cwd` and `branch` from running processes; reconcile `current_state` from transcript (existing)

**Choice:** Compare cached `cwd` against the process's actual `cwd`. If `cwd` changed, also re-derive `branch` via git. `current_state` reconciliation continues to use the existing transcript-based approach.

**Rationale:** `cwd` is directly observable from `/proc` or `lsof` via `enumerate_claude_processes()`. `branch` is derived from `cwd` via `git rev-parse`. `current_state` is only reliably determined from the transcript, so the existing mechanism is preserved.

**Fields reconciled:**
- `cwd` — from process enumeration (matched by session_id or transcript path)
- `branch` — re-derived from `cwd` when `cwd` changes
- `current_state` — existing transcript-based reconciliation (unchanged)

**Fields NOT reconciled (and why):**
- `tmux_pane`, `tmux_session_name`, `tmux_window_name` — these are set at discovery and are tied to how the session was launched; re-resolving them mid-session could cause flapping
- `terminal_app` — set at registration, doesn't change for a running session
- `permission_mode` — derived from transcript, already handled by state inference
- `last_lines` — lazy-loaded, not persisted

### 4. Match processes to sessions by transcript path

**Choice:** Match running processes to cached sessions using the transcript file path (which contains the session ID and is unique per session) rather than `cwd`.

**Rationale:** `cwd` is not unique — multiple sessions can share a working directory. The transcript path is derived from the session ID and is the authoritative link between a process and its cached session. `ProcessInfo` from `enumerate_claude_processes()` provides the `cwd` but sessions are identified by `session_id`. We match by checking if a process's `cwd` corresponds to a session, then compare fields.

**Note:** Since `enumerate_claude_processes()` returns `ProcessInfo { pid, cwd }` and not session IDs, the matching will be cwd-based (session.cwd matches process.cwd). If a session's cwd no longer matches any process, the reaper handles removal. For reconciliation, we update the session's cwd if a process at the same transcript path location has a different cwd.

### 5. Broadcast `SessionUpdated` for reconciliation corrections (reuse existing event type)

**Choice:** Emit `StateEvent::SessionUpdated` (the same event the poller already uses for state changes) when reconciliation corrects a field, rather than introducing a new event type.

**Rationale:** WebSocket clients already handle `SessionUpdated` by replacing the full session snapshot. A new event type would require client-side changes for no behavioral difference. The existing event carries the complete session, so clients always get the latest values.

## Risks / Trade-offs

**[Increased per-cycle cost]** → Process enumeration adds ~1-5ms per poll cycle. Acceptable given the 5-second interval and typically small session count (<20).

**[CWD matching ambiguity]** → Multiple sessions can share a `cwd`, making process-to-session matching imprecise. → Mitigation: Only update `cwd` when there's a single unambiguous match, or when the session's existing `cwd` has no matching process but a new process `cwd` can be associated. In practice, most users run one session per directory.

**[Branch resolution overhead]** → Running `git rev-parse` when `cwd` changes adds subprocess cost. → Mitigation: Only run when `cwd` actually differs from cached value, which should be rare.

**[No new event type for reconciliation]** → Clients can't distinguish reconciliation updates from transcript-driven updates. → This is intentional: clients should treat all updates equally. If debugging needs arise, the server-side tracing logs distinguish them.
