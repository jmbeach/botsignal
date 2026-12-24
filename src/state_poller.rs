use crate::models::{AppState, StateEvent};
use chrono::{DateTime, Utc};

/// Info collected from a session while the lock is held (Phase 1).
struct SessionPollInfo {
    session_id: String,
    transcript_path: String,
    current_state: Option<String>,
    last_updated: Option<String>,
}

/// A state change to apply back to the session (Phase 3).
struct StateUpdate {
    session_id: String,
    new_state: String,
    mtime_rfc3339: String,
    /// uuid of the latest uuid-bearing transcript entry at detection time.
    /// Used to set `last_state_change_message_uuid` after shifting the prior
    /// `last` value down to `prev`.
    new_last_anchor_uuid: Option<String>,
}

/// Phase 1: Lock state, collect sessions that have transcript paths, unlock.
fn collect_sessions_to_check(state: &AppState) -> Vec<SessionPollInfo> {
    let guard = state.lock().unwrap_or_else(|e| {
        eprintln!("[botsignal] Recovered poisoned mutex in collect_sessions_to_check");
        e.into_inner()
    });
    guard
        .sessions
        .values()
        .filter_map(|s| {
            s.transcript_path.as_ref().map(|tp| SessionPollInfo {
                session_id: s.session_id.clone(),
                transcript_path: tp.clone(),
                current_state: s.current_state.clone(),
                last_updated: s.last_updated.clone(),
            })
        })
        .collect()
}

/// Phase 2: File I/O without holding any lock.
/// For each session, stat the transcript file. If mtime is newer than
/// `last_updated`, re-infer the state. If it differs, produce a StateUpdate.
// @spec SESS-019
fn check_transcripts(sessions: Vec<SessionPollInfo>) -> Vec<StateUpdate> {
    let mut updates = Vec::new();

    for info in sessions {
        // stat() the transcript file to get mtime
        let metadata = match std::fs::metadata(&info.transcript_path) {
            Ok(m) => m,
            Err(_) => continue,
        };

        let mtime: DateTime<Utc> = match metadata.modified() {
            Ok(t) => t.into(),
            Err(_) => continue,
        };

        let mtime_rfc3339 = mtime.to_rfc3339();

        // Skip if mtime hasn't changed since last_updated
        if let Some(ref last) = info.last_updated
            && let Ok(last_dt) = DateTime::parse_from_rfc3339(last)
            && mtime <= last_dt.with_timezone(&Utc)
        {
            continue;
        }

        // Re-infer state from transcript
        let new_state = crate::process_discovery::infer_session_state(&info.transcript_path);

        // Only produce an update if the state actually changed
        if info.current_state.as_deref() != Some(new_state.as_str()) {
            // Capture the latest uuid-bearing transcript entry at detection
            // time. This is read in Phase 2 (no lock held) per Decision 10.
            let new_last_anchor_uuid =
                crate::process_discovery::read_last_message_uuid(&info.transcript_path);

            updates.push(StateUpdate {
                session_id: info.session_id,
                new_state,
                mtime_rfc3339,
                new_last_anchor_uuid,
            });
        }
    }

    updates
}

/// Phase 3: Lock state, apply updates, broadcast changes.
// @spec SESS-001, REG-025, WS-009
fn apply_state_updates(state: &AppState, updates: &[StateUpdate]) {
    if updates.is_empty() {
        return;
    }

    let mut guard = state.lock().unwrap_or_else(|e| {
        eprintln!("[botsignal] Recovered poisoned mutex in apply_state_updates");
        e.into_inner()
    });

    for update in updates {
        if let Some(session) = guard.sessions.get_mut(&update.session_id) {
            // Re-check that the inferred state still differs from the stored
            // state under the lock, so we don't shift anchors if a concurrent
            // writer (e.g. /notify) already moved current_state to match.
            if session.current_state.as_deref() == Some(update.new_state.as_str()) {
                continue;
            }

            tracing::info!(
                session_id = %update.session_id,
                old_state = ?session.current_state,
                new_state = %update.new_state,
                "State poller detected state change"
            );

            // Lagging two-anchor shift: prev = current; current = uuid_at_detection.
            let prior_last = session.last_state_change_message_uuid.clone();
            session.prev_state_change_message_uuid = prior_last;
            session.last_state_change_message_uuid = update.new_last_anchor_uuid.clone();

            session.current_state = Some(update.new_state.clone());
            session.last_updated = Some(update.mtime_rfc3339.clone());
            let snapshot = session.clone();
            guard.broadcast(StateEvent::SessionUpdated { session: snapshot });
        }
        // If the session was removed between phases, safely skip it
    }
}

/// Orchestrator: collect → check → apply (two lock acquisitions, no lock during I/O).
pub fn poll_state_shared(state: &AppState) {
    let sessions = collect_sessions_to_check(state);
    let updates = check_transcripts(sessions);
    apply_state_updates(state, &updates);
}

/// Spawn a background task that polls transcript files every 5 seconds.
// @spec SESS-018
pub fn spawn_state_poller(state: AppState) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            poll_state_shared(&state);
        }
    });
}

/// Exposed helpers for integration tests.
pub mod testing {
    use super::*;

    /// Expose internals for integration tests.
    pub fn collect_sessions_to_check_pub(
        state: &AppState,
    ) -> Vec<(String, String, Option<String>, Option<String>)> {
        collect_sessions_to_check(state)
            .into_iter()
            .map(|s| {
                (
                    s.session_id,
                    s.transcript_path,
                    s.current_state,
                    s.last_updated,
                )
            })
            .collect()
    }

    pub fn check_transcripts_pub(
        sessions: Vec<(String, String, Option<String>, Option<String>)>,
    ) -> Vec<(String, String, String)> {
        let infos: Vec<SessionPollInfo> = sessions
            .into_iter()
            .map(|(id, path, state, updated)| SessionPollInfo {
                session_id: id,
                transcript_path: path,
                current_state: state,
                last_updated: updated,
            })
            .collect();
        check_transcripts(infos)
            .into_iter()
            .map(|u| (u.session_id, u.new_state, u.mtime_rfc3339))
            .collect()
    }

    /// Anchor-aware variant: callers pass `(session_id, new_state, mtime, new_last_anchor_uuid)`
    /// so anchor-shift behavior can actually be exercised from tests. The
    /// 3-tuple `apply_state_updates_pub` below predates the anchor logic and
    /// hardcodes the anchor to `None`; prefer this entry point for new tests.
    pub fn apply_state_updates_with_anchor_pub(
        state: &AppState,
        updates: Vec<(String, String, String, Option<String>)>,
    ) {
        let updates: Vec<StateUpdate> = updates
            .into_iter()
            .map(|(id, new_state, mtime, anchor)| StateUpdate {
                session_id: id,
                new_state,
                mtime_rfc3339: mtime,
                new_last_anchor_uuid: anchor,
            })
            .collect();
        apply_state_updates(state, &updates);
    }

    pub fn apply_state_updates_pub(state: &AppState, updates: Vec<(String, String, String)>) {
        let updates: Vec<StateUpdate> = updates
            .into_iter()
            .map(|(id, new_state, mtime)| StateUpdate {
                session_id: id,
                new_state,
                mtime_rfc3339: mtime,
                new_last_anchor_uuid: None,
            })
            .collect();
        apply_state_updates(state, &updates);
    }
}
