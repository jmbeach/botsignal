use crate::models::{AppState, Session, State};
use crate::process_discovery::{ProcessInfo, enumerate_claude_processes};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Canonical paths for the absolute paths among `paths` that resolve. Touches the
/// filesystem, so callers run it without holding the session-state lock.
// @spec REAP-020, REAP-021
pub fn resolve_cwds<'a>(paths: impl IntoIterator<Item = &'a str>) -> HashMap<String, String> {
    paths
        .into_iter()
        .filter(|path| Path::new(path).is_absolute())
        .filter_map(|path| {
            let real = std::fs::canonicalize(path).ok()?;
            Some((path.to_string(), real.to_string_lossy().into_owned()))
        })
        .collect()
}

/// A path as compared by the reaper: its canonical form when `resolved` has one,
/// otherwise exactly as recorded. Compared as text, because `Path` equality
/// would ignore a trailing slash on a path that did not resolve.
fn canonical<'a>(path: &'a str, resolved: &'a HashMap<String, String>) -> &'a str {
    resolved.get(path).map_or(path, String::as_str)
}

/// Returns the ids of sessions that are stale for this sweep. A known `pid`
/// decides by itself; without one, the session's `cwd` is compared with each
/// process's working directory by canonical path. Does no filesystem access:
/// canonical paths come from `resolved` (see [`resolve_cwds`]).
// @spec REAP-004, REAP-005, REAP-006, REAP-014, REAP-016, REAP-018, REAP-019, REAP-020, REAP-022
pub fn check_session_liveness(
    sessions: &HashMap<String, Session>,
    processes: &[ProcessInfo],
    resolved: &HashMap<String, String>,
) -> HashSet<String> {
    let process_pids: HashSet<u32> = processes.iter().map(|p| p.pid).collect();
    let process_cwds: HashSet<&str> = processes
        .iter()
        .map(|p| canonical(&p.cwd, resolved))
        .collect();

    let snapshot: Vec<(u32, &str)> = processes
        .iter()
        .map(|p| (p.pid, canonical(&p.cwd, resolved)))
        .collect();
    tracing::debug!(
        process_count = processes.len(),
        processes = ?snapshot,
        "check_session_liveness: enumerated Claude processes"
    );

    let mut stale = HashSet::new();
    for (id, session) in sessions {
        let (decided_by, alive) = match (session.pid, &session.cwd) {
            (Some(pid), _) => ("pid", process_pids.contains(&pid)),
            (None, Some(cwd)) => ("cwd", process_cwds.contains(canonical(cwd, resolved))),
            (None, None) => ("none", false),
        };
        tracing::debug!(
            session_id = %id,
            pid = ?session.pid,
            cwd = ?session.cwd,
            decided_by,
            alive,
            "check_session_liveness: session liveness"
        );
        if !alive {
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
// @spec REAP-008, REAP-009, REAP-010, REAP-011, REAP-012, REAP-013, REAP-017, REG-015, SESS-030, WS-005
pub fn run_sweep(state: &mut State, processes: &[ProcessInfo], resolved: &HashMap<String, String>) {
    let stale_ids = check_session_liveness(&state.sessions, processes, resolved);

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
        state.tracking.forget_session(id);
        state.broadcast(crate::models::StateEvent::SessionRemoved {
            session_id: id.clone(),
        });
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

/// Run a sweep over the shared state. The paths to compare are collected under
/// the lock, canonicalized with it released, and the sweep runs under it again.
// @spec REAP-021
pub fn run_sweep_shared(state: &AppState, processes: &[ProcessInfo]) {
    let lock = || {
        state.lock().unwrap_or_else(|e| {
            eprintln!("[botsignal] Recovered poisoned mutex in run_sweep_shared");
            e.into_inner()
        })
    };
    let session_cwds: Vec<String> = lock()
        .sessions
        .values()
        .filter(|s| s.pid.is_none())
        .filter_map(|s| s.cwd.clone())
        .collect();
    let resolved = resolve_cwds(
        processes
            .iter()
            .map(|p| p.cwd.as_str())
            .chain(session_cwds.iter().map(String::as_str)),
    );
    run_sweep(&mut lock(), processes, &resolved);
}

/// Sweep on a process listing, or skip the sweep if the listing failed (`None`),
/// leaving sessions and strikes as they are.
// @spec REAP-023, REAP-024
pub fn sweep_listing(state: &AppState, listing: Option<&[ProcessInfo]>) {
    if let Some(processes) = listing {
        run_sweep_shared(state, processes);
    }
}

/// What to tell the user when process listings start or stop failing, or `None`
/// if nothing changed.
// @spec REAP-025, REAP-026, REAP-027
pub fn listing_report(was_failing: bool, is_failing: bool) -> Option<&'static str> {
    match (was_failing, is_failing) {
        (false, true) => Some(
            "Warning: the process table could not be read, so stale sessions are not being removed.",
        ),
        (true, false) => {
            Some("The process table can be read again; stale sessions are being removed again.")
        }
        _ => None,
    }
}

/// Spawn a background task that periodically reaps stale sessions.
// @spec REAP-001, REAP-002, REAP-003, REAP-025, REAP-026, REAP-027
pub fn spawn_reaper(state: AppState) {
    tokio::spawn(async move {
        let mut was_failing = false;
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            let listing = enumerate_claude_processes();
            let is_failing = listing.is_none();
            if let Some(report) = listing_report(was_failing, is_failing) {
                // stderr rather than `tracing`, so RUST_LOG cannot hide it.
                eprintln!("{report}");
            }
            was_failing = is_failing;
            sweep_listing(&state, listing.as_deref());
        }
    });
}
