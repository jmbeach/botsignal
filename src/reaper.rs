use crate::models::{AppState, Session, State};
use crate::process_discovery::{enumerate_claude_processes, ProcessInfo};
use std::collections::{HashMap, HashSet};

/// Returns session IDs whose CWD doesn't match any running process CWD.
/// Sessions with `None` cwd are considered stale.
// @spec REAP-004, REAP-005, REAP-006, REAP-014, REAP-016
pub fn check_session_liveness(
    sessions: &HashMap<String, Session>,
    processes: &[ProcessInfo],
) -> HashSet<String> {
    let process_cwds: HashSet<&str> = processes.iter().map(|p| p.cwd.as_str()).collect();

    tracing::debug!(
        process_cwd_count = process_cwds.len(),
        process_cwds = ?process_cwds,
        "check_session_liveness: process CWDs used for comparison"
    );

    let mut stale = HashSet::new();
    for (id, session) in sessions {
        let is_stale = match &session.cwd {
            Some(cwd) => {
                let alive = process_cwds.contains(cwd.as_str());
                tracing::debug!(
                    session_id = %id,
                    session_cwd = %cwd,
                    alive,
                    "check_session_liveness: session liveness"
                );
                !alive
            }
            None => {
                tracing::debug!(
                    session_id = %id,
                    "check_session_liveness: session has no CWD, marking stale"
                );
                true
            }
        };
        if is_stale {
            stale.insert(id.clone());
        }
    }
    stale
}

/// Run a single reaper sweep against mutable state.
///
/// - Sessions in `stale_candidates` that are still stale: removed from sessions and candidates.
/// - Newly stale sessions: added to `stale_candidates` (grace period).
/// - Previously stale sessions that are now alive: removed from `stale_candidates`.
// @spec REAP-008, REAP-009, REAP-010, REAP-011, REAP-012, REAP-013, REAP-017
pub fn run_sweep(state: &mut State, processes: &[ProcessInfo]) {
    let stale_ids = check_session_liveness(&state.sessions, processes);

    // Sessions that were candidates AND are still stale → remove
    let to_remove: HashSet<String> = state
        .stale_candidates
        .iter()
        .filter(|id| stale_ids.contains(*id))
        .cloned()
        .collect();

    for id in &to_remove {
        state.sessions.remove(id);
        state.stale_candidates.remove(id);
        state.broadcast(crate::models::StateEvent::SessionRemoved { session_id: id.clone() });
        tracing::info!(session_id = %id, "Reaped stale session");
    }

    // Newly stale sessions → add to candidates
    let mut newly_stale_count = 0usize;
    for id in &stale_ids {
        if !to_remove.contains(id) {
            state.stale_candidates.insert(id.clone());
            newly_stale_count += 1;
        }
    }

    // Candidates that recovered → remove from candidates
    let recovered: Vec<String> = state
        .stale_candidates
        .iter()
        .filter(|id| !stale_ids.contains(*id))
        .cloned()
        .collect();

    for id in recovered {
        state.stale_candidates.remove(&id);
    }

    tracing::debug!(
        sessions_checked = state.sessions.len(),
        newly_stale_candidates = newly_stale_count,
        removed = to_remove.len(),
        "run_sweep: sweep complete"
    );
}

/// Lock the shared state and run a sweep.
pub fn run_sweep_shared(state: &AppState, processes: &[ProcessInfo]) {
    let mut guard = state.lock().unwrap_or_else(|e| {
        eprintln!("[botsignal] Recovered poisoned mutex in run_sweep_shared");
        e.into_inner()
    });
    run_sweep(&mut guard, processes);
}

/// Spawn a background task that periodically reaps stale sessions.
// @spec REAP-001, REAP-002, REAP-003
pub fn spawn_reaper(state: AppState) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            let processes = enumerate_claude_processes();
            run_sweep_shared(&state, &processes);
        }
    });
}
