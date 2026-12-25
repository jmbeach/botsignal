# Arrow: session-registry

The `Session` record and its wire format, plus the add / remove / status / pin / navigate endpoints and `last_updated` semantics.

## Status

**MAPPED** - 2026-12-23. The LLD and 48 EARS specs were drafted from a line-by-line reading of `models.rs` and the registry handlers. No open gaps, but one deferred spec (REG-028) records a behaviour the LLD treats as a defect. Spec-to-test verification has not been run.

## References

### HLD
- `docs/high-level-design.md` — the `session-registry` (REG) row of the segment table; the rebuild-don't-persist tenet and the in-memory-state decision.

### LLD
- `docs/intent/session-registry/session-registry-design.md`

### EARS
- `docs/intent/session-registry/session-registry-specs.md` (48 specs)

### Tests
- `tests/session_tests.rs`, `tests/session_model_tests.rs` — the record and its serde contract
- `tests/session_add_context_tests.rs`, `tests/session_model_context_tests.rs` — branch and tmux enrichment on registration
- `tests/session_last_updated_tests.rs` — the `last_updated` rules
- `tests/pin_tests.rs` — `POST /pin`
- `tests/navigate_tests.rs`, `tests/platform_navigate_route_tests.rs` — `POST /navigate`
- `tests/status_context_tests.rs`, `tests/status_last_lines_tests.rs` — the `GET /status` payload
- `tests/session_pid_tests.rs` — the `pid` field and the strike clearing on registration and removal
- `tests/pane_state_source_tests.rs` — permission mode and state from the pane at registration, and `last_updated` on poller writes
- `tests/session_replacement_tests.rs` — replacing an ended session on the same pane, overlapping registrations, and held pins
- `tests/claude_ancestor_tests.rs` — replacement driven by real process trees (`REG-037`, `REG-038`)
- `tests/cli_tests.rs`, `tests/daemon_tests.rs`, `tests/session_state_tests.rs` — registration, removal, `/status`, and the record from other segments' tests (`REG-002`, `REG-005`, `REG-013`, `REG-017`)
- `tests/ws_streaming_tests.rs` — `SessionAdded` on registration (`REG-012`)
- `tests/reaper_integration_tests.rs` — a session leaving through the reaper (`REG-015`)
- `tests/common/mod.rs` — the shared `Session` and `SessionAddRequest` builders this segment owns

### Code
- `src/models.rs` (`Session`, `State`, request/response types)
- `src/routes.rs` (`session_add`, `session_remove`, `status`, `pin`, `navigate`)
- `src/state_poller.rs`, `src/process_discovery.rs` — `last_updated` on poller and discovery writes (`REG-025`, `REG-026`)
- `src/reaper.rs` (`run_sweep`) — removal without a request (`REG-015`)

## Architecture

**Purpose:** Hold the one authoritative map of tracked sessions in memory, accept what hooks report, and enrich it best-effort. Nothing is persisted; a restart rebuilds from discovery.

**Key Components:**
1. `Session` — sixteen fields with a deliberate serde split: `session_id` always present, ten always emitted (null when absent), four omitted entirely when absent, `pinned` always emitted with a `false` default.
2. `POST /session-add` — builds a fresh record, filling an absent `permission_mode` from the pane reading, `branch` from git, and tmux names from the pane. It also removes the sessions on the same pane known to have ended (its process has exited, or the new session has the same pid and a `source` of `resume` or `clear`), which `/resume` and `/clear` leave behind when Claude Code cancels their `SessionEnd` hook.
3. `POST /session-remove`, replacement by a new session, and the reaper sweep — the three paths out of the registry, all broadcasting `SessionRemoved`. A pin removed through `/session-remove` is held on `State` for the next session with the same pane and pid.
4. `GET /status` — serializes every session with `last_lines` populated onto a clone.
5. `POST /pin` — the one mutation that leaves `last_updated` alone.
6. `POST /navigate` — validates the session and its pane, then hands off to the platform segment.

## EARS Coverage

| Category | Spec IDs | Implemented | Deferred | Gaps |
|----------|----------|-------------|----------|------|
| Session record & serialization | REG-001 to REG-004 | 4 | 0 | 0 |
| Registration (`POST /session-add`) | REG-005 to REG-012, REG-028, REG-032, REG-033, REG-035, REG-036 | 12 | 1 | 0 |
| Replacing an ended session | REG-037 to REG-042, REG-048 | 7 | 0 | 0 |
| Keeping a pin across session ids | REG-043 to REG-047 | 5 | 0 | 0 |
| Deregistration (`POST /session-remove`) | REG-013 to REG-015, REG-034 | 4 | 0 | 0 |
| Reading (`GET /status`) | REG-016 to REG-020 | 5 | 0 | 0 |
| Pinning (`POST /pin`) | REG-021 to REG-023 | 3 | 0 | 0 |
| `last_updated` | REG-024 to REG-027 | 4 | 0 | 0 |
| Navigation (`POST /navigate`) | REG-029 to REG-031 | 3 | 0 | 0 |

**Summary:** 47 of 47 active specs implemented; 1 deferred; no open gaps.

## Key Findings

1. **A duplicate `POST /session-add` silently discards user state** — it resets `pinned` to `false` and both state-change anchors to their registration values, so a re-fired `SessionStart` hook throws away the user's pin and the activity-window baseline. Recorded as `REG-028` and marked deferred, though the LLD describes it as a defect rather than an accepted behaviour.
2. **Two tmux resolvers across the registry's paths** — `session_add` calls the concrete `tmux::resolve_tmux_context` directly while `/notify` goes through the injectable `state.tmux_resolver`. Only the latter is fakeable, so `tmux_session_name` and `tmux_window_name` are never exercised as populated values on the registration path (`REG-009`).
3. **Unknown sessions get inconsistent status codes** — `session-remove` returns `200`, `pin` returns `404` (`REG-014` versus `REG-022`).
4. **`last_lines` never lives in the registry** — it is `None` in the map at all times and populated onto a clone for the duration of a `/status` response, so a direct-state test will never observe it set. It is also `#[serde(default)]`-deserializable despite being response-only.
5. **Pinning is invisible to the reaper** — a pinned session whose process has exited is removed like any other (`REAP-012`), and nothing tests the interaction.
6. **All fields of `State` are public**, so any module can mutate the session map directly; there are no invariant-preserving accessors, and nothing structurally prevents a writer from setting `current_state` to an unvalidated string.
7. **`session-add` always returns `200`**, including for a transcript path that does not exist and a tmux pane that no longer resolves. The registry accepts what the hook reports.

## Work Required

### Must Fix
1. Re-decide REG-028. Preserving `pinned` and both anchors across a duplicate `session-add` is a two-line change that prevents silent loss of user state; leaving it deferred should be a deliberate choice, not an artefact of the mapping.

### Should Fix
2. Route `session_add`'s tmux enrichment through the injectable `state.tmux_resolver`, so `REG-009` becomes testable without a live tmux server.
3. Make `session-remove` and `pin` agree on the unknown-session status code.

### Nice to Have
4. Give `State` invariant-preserving accessors instead of public fields.
5. Cover the pinned-session-versus-reaper interaction (`REG-021` against `REAP-012`).
6. Drop `#[serde(default)]` from the response-only `last_lines` field.
