use crate::models::{AppState, Session, State};
use crate::process_discovery::{enumerate_claude_processes, ProcessInfo};
use std::collections::{HashMap, HashSet};

/// Returns session IDs whose CWD doesn't match any running process CWD.
/// Sessions with `None` cwd are considered stale.
pub fn check_session_liveness(
    sessions: &HashMap<String, Session>,
    processes: &[ProcessInfo],
) -> HashSet<String> {
    let process_cwds: HashSet<&str> = processes.iter().filter_map(|p| p.cwd.as_deref()).collect();

    sessions
        .iter()
        .filter(|(_, session)| match &session.cwd {
            Some(cwd) => !process_cwds.contains(cwd.as_str()),
            None => true,
        })
        .map(|(id, _)| id.clone())
        .collect()
}

/// Run a single reaper sweep against mutable state.
///
/// - Sessions in `stale_candidates` that are still stale: removed from sessions and candidates.
/// - Newly stale sessions: added to `stale_candidates` (grace period).
/// - Previously stale sessions that are now alive: removed from `stale_candidates`.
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
    for id in &stale_ids {
        if !to_remove.contains(id) {
            state.stale_candidates.insert(id.clone());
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
pub fn spawn_reaper(state: AppState) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            let platform = {
                let guard = state.lock().unwrap_or_else(|e| {
                    eprintln!("[botsignal] Recovered poisoned mutex in spawn_reaper");
                    e.into_inner()
                });
                guard.platform.clone()
            };
            let processes = enumerate_claude_processes(&*platform);
            run_sweep_shared(&state, &processes);
        }
    });
}
