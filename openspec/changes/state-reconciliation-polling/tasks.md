## 1. Data Structures

- [ ] 1.1 Add `ReconciliationInfo` struct to `state_poller.rs` to hold cached session fields (`session_id`, `cwd`, `branch`) collected during Phase 1
- [ ] 1.2 Add `ReconciliationUpdate` struct to `state_poller.rs` to hold corrected field values (`session_id`, `new_cwd`, `new_branch`) produced during Phase 2b

## 2. Collection Phase (Phase 1 Extension)

- [ ] 2.1 Extend `collect_sessions_to_check()` to also return `ReconciliationInfo` for each session (collect `cwd` and `branch` alongside existing `SessionPollInfo`)

## 3. Process Enumeration

- [ ] 3.1 Add `enumerate_claude_processes()` call at the start of `poll_state_shared()`, before any lock acquisition, storing the result for use in reconciliation

## 4. Reconciliation Check (Phase 2b)

- [ ] 4.1 Implement `check_reconciliation()` function that compares cached `ReconciliationInfo` fields against actual process `cwd` values from the enumerated process list
- [ ] 4.2 When `cwd` differs, re-derive `branch` from the new `cwd` using the existing git branch resolution logic
- [ ] 4.3 Produce `ReconciliationUpdate` entries only when cached values actually differ from actual values

## 5. Apply Reconciliation (Phase 3 Extension)

- [ ] 5.1 Extend `apply_state_updates()` (or add `apply_reconciliation_updates()`) to write corrected `cwd` and `branch` values back to session state
- [ ] 5.2 Broadcast `StateEvent::SessionUpdated` with the full corrected session snapshot for each reconciliation correction

## 6. Orchestration

- [ ] 6.1 Update `poll_state_shared()` to call process enumeration, pass results to reconciliation check, and apply reconciliation updates alongside existing state updates
- [ ] 6.2 Ensure reconciliation is skipped (not errored) when process enumeration returns empty or fails

## 7. Testing

- [ ] 7.1 Add unit test: reconciliation detects and corrects `cwd` drift when process reports different `cwd` than cached
- [ ] 7.2 Add unit test: reconciliation re-derives `branch` when `cwd` changes
- [ ] 7.3 Add unit test: no reconciliation update when cached fields match actual state
- [ ] 7.4 Add unit test: reconciliation skipped when no matching process found for a session
- [ ] 7.5 Add unit test: `SessionUpdated` event is broadcast when reconciliation corrects a field
- [ ] 7.6 Expose reconciliation helpers via `state_poller::testing` module for integration tests
