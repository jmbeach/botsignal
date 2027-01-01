use crate::models::{AppState, Session, StateEvent, StateSource};
use crate::pane::{PaneReading, UnreadableReason};
use crate::process_discovery::ReadNotCompleted;
use chrono::{DateTime, Utc};
use std::time::Duration;

/// How long the poller waits after one cycle finishes before starting the
/// next (SESS-018).
pub const POLL_INTERVAL: Duration = Duration::from_secs(2);

/// How long after a handled hook-driven request the poller leaves a
/// session's state alone (SESS-025).
pub const HOOK_GRACE: Duration = Duration::from_secs(3);

/// How many consecutive unreadable pane readings a session holds its state
/// through before it falls back to its transcript (SESS-024, SESS-036).
pub const UNREADABLE_BEFORE_FALLBACK: u32 = 3;

/// Make `session_id` the owner of `pane` unless the pane's current owner is a
/// different, still-running process: a Claude process started from inside the
/// owner's session inherits its pane but not its screen. Returns whether the
/// session owns the pane afterwards.
// @spec SESS-028
pub fn claim_pane(
    state: &mut crate::models::State,
    pane: &str,
    session_id: &str,
    pid: Option<u32>,
) -> bool {
    if let Some(owner) = state.tracking.owner_of(pane)
        && owner != session_id
        && let Some(owner_pid) = state.sessions.get(owner).and_then(|s| s.pid)
        && let Some(pid) = pid
        && owner_pid != pid
        && (state.process_alive)(owner_pid)
    {
        return false;
    }
    state.tracking.claim_pane(pane, session_id);
    true
}

/// Shift a session's state-change anchors for a real transition, under the
/// same lock as the state write. Only a completed read of the newest transcript
/// uuid replaces the last anchor. Otherwise it is kept, so the next activity
/// window starts one transition early instead of covering the whole transcript.
// @spec SESS-001, SESS-050
pub(crate) fn shift_anchors(
    session: &mut Session,
    newest_uuid: Result<Option<String>, ReadNotCompleted>,
) {
    session
        .prev_state_change_message_uuid
        .clone_from(&session.last_state_change_message_uuid);
    if let Ok(uuid) = newest_uuid {
        session.last_state_change_message_uuid = uuid;
    }
}

// ---------------------------------------------------------------------------
// Pane-first polling
// ---------------------------------------------------------------------------

/// Why a session with a pane is not reading it this cycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fallback {
    NoPane,
    /// Another session owns the pane (SESS-029).
    NotOwner,
    /// No session owns the pane, as after its owner was removed (SESS-030).
    Unowned,
    Unreadable(UnreadableReason),
}

impl Fallback {
    fn reason(self) -> &'static str {
        match self {
            Fallback::NoPane => "no tmux pane",
            Fallback::NotOwner => "pane owned by a different session",
            Fallback::Unowned => "pane has no owner",
            Fallback::Unreadable(reason) => reason.as_str(),
        }
    }
}

/// Phase 1 snapshot of one session.
struct PollInfo {
    session_id: String,
    /// The pane to read, when the session owns one.
    owned_pane: Option<String>,
    has_pane: bool,
    /// Some other session owns the pane this session names.
    pane_owned_elsewhere: bool,
    transcript_path: Option<String>,
    current_state: Option<String>,
    permission_mode: Option<String>,
    last_updated: Option<String>,
    previous_source: Option<StateSource>,
    in_grace: bool,
    /// Consecutive unreadable readings before this cycle.
    unreadable_streak: u32,
    /// When this snapshot was taken (SESS-038).
    snapshot_at: std::time::Instant,
}

/// Phase 2 result for one session.
struct Decision {
    session_id: String,
    source: StateSource,
    fallback: Option<Fallback>,
    new_state: Option<String>,
    new_mode: Option<String>,
    /// The branch the pane shows, whether or not it is new.
    shown_branch: Option<String>,
    /// The pane reads `active` or `idle` but shows no whole branch name.
    branch_missing: bool,
    /// Transcript mtime, written as `last_updated` on a state change (REG-025).
    mtime_rfc3339: Option<String>,
    /// The newest transcript uuid, read only for a state change.
    newest_uuid: Result<Option<String>, ReadNotCompleted>,
    had_owned_pane: bool,
    /// The pane a `StateSource::Pane` decision was read from.
    read_pane: Option<String>,
    /// The reading matched no classification rule (SESS-037).
    unrecognised: bool,
    /// Consecutive unreadable readings including this one; 0 resets it.
    unreadable_streak: u32,
    snapshot_at: std::time::Instant,
}

fn transcript_mtime(path: &str) -> Option<DateTime<Utc>> {
    std::fs::metadata(path)
        .ok()?
        .modified()
        .ok()
        .map(Into::into)
}

/// Phase 1: snapshot every session with a pane or a transcript, and log pane
/// conflicts (SESS-029).
fn collect_poll_infos(state: &AppState) -> Vec<PollInfo> {
    let mut guard = state.lock().unwrap_or_else(|e| {
        eprintln!("[botsignal] Recovered poisoned mutex in collect_poll_infos");
        e.into_inner()
    });
    let guard = &mut *guard;
    let now = std::time::Instant::now();
    let mut infos = Vec::new();
    for s in guard.sessions.values() {
        let mut owned_pane = None;
        let mut pane_owned_elsewhere = false;
        if let Some(pane) = &s.tmux_pane {
            match guard.tracking.owner_of(pane).map(str::to_string) {
                Some(owner) if owner == s.session_id => owned_pane = Some(pane.clone()),
                Some(owner) => {
                    pane_owned_elsewhere = true;
                    let pair = (s.session_id.clone(), owner.clone());
                    if guard.tracking.logged_conflicts.insert(pair) {
                        tracing::info!(
                            session_id = %s.session_id,
                            owner = %owner,
                            pane = %pane,
                            "session names a tmux pane owned by a different session; its state comes from its transcript"
                        );
                    }
                }
                None => {
                    let pair = (s.session_id.clone(), pane.clone());
                    if guard.tracking.logged_unowned.insert(pair) {
                        tracing::info!(
                            session_id = %s.session_id,
                            pane = %pane,
                            "session names a tmux pane with no owner; its state comes from its transcript"
                        );
                    }
                }
            }
        }
        let in_grace = guard
            .tracking
            .last_hook_at
            .get(&s.session_id)
            .is_some_and(|at| now.duration_since(*at) < HOOK_GRACE);
        infos.push(PollInfo {
            session_id: s.session_id.clone(),
            owned_pane,
            has_pane: s.tmux_pane.is_some(),
            pane_owned_elsewhere,
            transcript_path: s.transcript_path.clone(),
            current_state: s.current_state.clone(),
            permission_mode: s.permission_mode.clone(),
            last_updated: s.last_updated.clone(),
            previous_source: guard.tracking.last_source.get(&s.session_id).copied(),
            in_grace,
            unreadable_streak: guard
                .tracking
                .unreadable_streak
                .get(&s.session_id)
                .copied()
                .unwrap_or(0),
            snapshot_at: now,
        });
    }
    infos
}

/// Take a reading of every owned pane at once (SESS-033).
fn read_panes(reader: &crate::models::PaneReader, infos: &[PollInfo]) -> Vec<Option<PaneReading>> {
    std::thread::scope(|scope| {
        let handles: Vec<_> = infos
            .iter()
            .map(|info| {
                info.owned_pane
                    .as_deref()
                    .map(|pane| scope.spawn(move || reader(pane)))
            })
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.map(|h| {
                    h.join()
                        .unwrap_or(PaneReading::Unreadable(UnreadableReason::CaptureFailed))
                })
            })
            .collect()
    })
}

/// Phase 2: decide each session's state without holding the lock.
fn decide(info: PollInfo, reading: Option<PaneReading>) -> Decision {
    let mtime = info.transcript_path.as_deref().and_then(transcript_mtime);
    let mut decision = Decision {
        session_id: info.session_id.clone(),
        source: StateSource::Transcript,
        fallback: None,
        new_state: None,
        new_mode: None,
        shown_branch: None,
        branch_missing: false,
        mtime_rfc3339: mtime.map(|m| m.to_rfc3339()),
        newest_uuid: Err(ReadNotCompleted),
        had_owned_pane: info.owned_pane.is_some(),
        read_pane: None,
        unrecognised: false,
        unreadable_streak: 0,
        snapshot_at: info.snapshot_at,
    };

    if let Some(PaneReading::Unreadable(_)) = reading {
        decision.unreadable_streak = info.unreadable_streak + 1;
    }
    match reading {
        Some(PaneReading::Readable(c)) => {
            decision.source = StateSource::Pane;
            decision.read_pane = info.owned_pane.clone();
            match c.state {
                Some(state) if !info.in_grace => decision.new_state = Some(state.to_string()),
                Some(_) => {}
                None => decision.unrecognised = true,
            }
            if let Some(mode) = c.permission_mode
                && info.permission_mode.as_deref() != Some(mode)
            {
                decision.new_mode = Some(mode.to_string());
            }
            decision.branch_missing =
                c.branch.is_none() && matches!(c.state, Some("active" | "idle"));
            decision.shown_branch = c.branch;
        }
        // A few unreadable readings in a row keep the state on the pane
        // (SESS-036).
        Some(PaneReading::Unreadable(_))
            if decision.unreadable_streak < UNREADABLE_BEFORE_FALLBACK =>
        {
            decision.source = StateSource::Pane;
            decision.read_pane = info.owned_pane.clone();
        }
        other => {
            decision.fallback = Some(match other {
                Some(PaneReading::Unreadable(reason)) => Fallback::Unreadable(reason),
                _ if info.pane_owned_elsewhere => Fallback::NotOwner,
                _ if info.has_pane => Fallback::Unowned,
                _ => Fallback::NoPane,
            });
            if !info.in_grace
                && let Some(path) = info.transcript_path.as_deref()
            {
                let switched_from_pane = info.previous_source == Some(StateSource::Pane);
                let unchanged = match (mtime, info.last_updated.as_deref()) {
                    (Some(m), Some(last)) => {
                        DateTime::parse_from_rfc3339(last).is_ok_and(|l| m <= l.with_timezone(&Utc))
                    }
                    (None, _) => true,
                    _ => false,
                };
                if switched_from_pane || !unchanged {
                    decision.new_state = Some(crate::process_discovery::infer_session_state(path));
                }
            }
        }
    }

    if let Some(new) = &decision.new_state {
        if info.current_state.as_deref() == Some(new.as_str()) {
            decision.new_state = None;
        } else if let Some(path) = info.transcript_path.as_deref() {
            decision.newest_uuid = crate::process_discovery::read_last_message_uuid(path);
        }
    }
    decision
}

/// Phase 3: apply decisions under the lock, log source changes, and send one
/// `SessionUpdated` per changed session. Returns the pane-detected changes
/// (session ID, new state) for phase 4 to report.
fn apply_decisions(
    state: &AppState,
    decisions: Vec<Decision>,
) -> Vec<(String, String, std::time::Instant)> {
    let mut reports = Vec::new();
    let mut guard = state.lock().unwrap_or_else(|e| {
        eprintln!("[botsignal] Recovered poisoned mutex in apply_decisions");
        e.into_inner()
    });
    let guard = &mut *guard;
    for d in decisions {
        let Some(session) = guard.sessions.get_mut(&d.session_id) else {
            continue; // removed between phases
        };
        // A request that wrote the record after the snapshot replaced or
        // overruled what this update was decided from (SESS-038).
        if guard
            .tracking
            .last_write
            .get(&d.session_id)
            .is_some_and(|at| *at > d.snapshot_at)
        {
            continue;
        }
        // A pane reading applies only while the session still owns the pane
        // it was read from: a `/session-add` during the captures may have
        // claimed it for another session, or re-registered this one on a
        // different pane (SESS-023).
        if let Some(pane) = &d.read_pane
            && (guard.tracking.owner_of(pane) != Some(d.session_id.as_str())
                || session.tmux_pane.as_deref() != Some(pane.as_str()))
        {
            continue;
        }
        if d.unreadable_streak == 0 {
            guard.tracking.unreadable_streak.remove(&d.session_id);
        } else {
            guard
                .tracking
                .unreadable_streak
                .insert(d.session_id.clone(), d.unreadable_streak);
        }
        if d.unrecognised {
            if guard
                .tracking
                .logged_unrecognised
                .insert(d.session_id.clone())
            {
                tracing::info!(
                    session_id = %d.session_id,
                    "session's pane shows an unrecognised screen; keeping its state"
                );
            }
        } else if d.source == StateSource::Pane && d.unreadable_streak == 0 {
            guard.tracking.logged_unrecognised.remove(&d.session_id);
        }

        let previous = guard
            .tracking
            .last_source
            .insert(d.session_id.clone(), d.source);
        let reason = match d.fallback {
            Some(fallback) => fallback.reason(),
            // Unreadable, but not for long enough to fall back (SESS-036).
            None if d.unreadable_streak > 0 => "pane owned, waiting for a readable reading",
            None => "pane readable",
        };
        match previous {
            Some(prev) if prev != d.source => tracing::info!(
                session_id = %d.session_id,
                from = prev.as_str(),
                to = d.source.as_str(),
                reason,
                "state source changed"
            ),
            None if d.had_owned_pane && d.source == StateSource::Transcript => tracing::info!(
                session_id = %d.session_id,
                from = StateSource::Pane.as_str(),
                to = d.source.as_str(),
                reason,
                "state source changed"
            ),
            _ => {}
        }
        if d.fallback == Some(Fallback::NoPane)
            && guard.tracking.logged_no_pane.insert(d.session_id.clone())
        {
            tracing::info!(
                session_id = %d.session_id,
                "session has no tmux pane; its state comes from its transcript"
            );
        }

        // A hook handled after this cycle's snapshot still holds the state
        // (SESS-025): the reading predates it.
        let in_grace = guard
            .tracking
            .last_hook_at
            .get(&d.session_id)
            .is_some_and(|at| at.elapsed() < HOOK_GRACE);
        let mut changed = false;
        if let Some(new_state) = d.new_state.filter(|_| !in_grace)
            && session.current_state.as_deref() != Some(new_state.as_str())
        {
            // Pane-detected: read from the pane after a cycle that was already
            // on the pane, so neither a first reading nor a switch back from
            // the transcript notifies (SESS-040, SESS-041). A move into
            // `active` only dismisses, so any reading reports it, with the
            // snapshot time a late dismissal compares against (SESS-044).
            if new_state == "active"
                || (d.source == StateSource::Pane && previous == Some(StateSource::Pane))
            {
                reports.push((d.session_id.clone(), new_state.clone(), d.snapshot_at));
            }
            tracing::info!(
                session_id = %d.session_id,
                old_state = ?session.current_state,
                new_state = %new_state,
                source = d.source.as_str(),
                "State poller detected state change"
            );
            shift_anchors(session, d.newest_uuid);
            session.current_state = Some(new_state);
            // A pane reading has no file time of its own (REG-025).
            session.last_updated = Some(match d.source {
                StateSource::Pane => Utc::now().to_rfc3339(),
                StateSource::Transcript => {
                    d.mtime_rfc3339.unwrap_or_else(|| Utc::now().to_rfc3339())
                }
            });
            changed = true;
        }
        if let Some(mode) = d.new_mode
            && session.permission_mode.as_deref() != Some(mode.as_str())
        {
            session.permission_mode = Some(mode);
            changed = true;
        }
        if d.shown_branch.is_some() && session.branch != d.shown_branch {
            session.branch = d.shown_branch;
            changed = true;
        }
        if d.branch_missing
            && session.branch.is_some()
            && guard.tracking.logged_no_branch.insert(d.session_id.clone())
        {
            tracing::info!(
                session_id = %d.session_id,
                "no whole branch name can be read from the session's pane; keeping the last known one"
            );
        }
        if changed {
            let snapshot = session.clone();
            guard.broadcast(StateEvent::SessionUpdated { session: snapshot });
        }
    }
    reports
}

/// One poll cycle: collect → read panes and transcripts → apply → report.
/// The lock is never held across a capture, a file read or a report.
// @spec SESS-040, SESS-041, SESS-043, SESS-044, SESS-001, SESS-019, SESS-023, SESS-024, SESS-025, SESS-026, SESS-027, SESS-029, SESS-031, SESS-033, SESS-034, SESS-035, SESS-036, SESS-037, SESS-038, SESS-039, SESS-051, SESS-052, SESS-053, SESS-054, REG-025, STREAM-009
pub fn poll_state_shared(state: &AppState) {
    let infos = collect_poll_infos(state);
    if infos.is_empty() {
        return;
    }
    let reader = state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .pane_reader
        .clone();
    let readings = read_panes(&reader, &infos);
    let decisions = infos
        .into_iter()
        .zip(readings)
        .map(|(info, reading)| decide(info, reading))
        .collect();
    let reports = apply_decisions(state, decisions);
    for (session_id, new_state, observed_at) in reports {
        crate::notify::pane_change(state, &session_id, &new_state, observed_at);
    }
}

/// Spawn the background poller: each cycle starts `POLL_INTERVAL` after the
/// previous one finishes.
// @spec SESS-018
pub fn spawn_state_poller(state: AppState) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(POLL_INTERVAL).await;
            let s = state.clone();
            let _ = tokio::task::spawn_blocking(move || poll_state_shared(&s)).await;
        }
    });
}

/// Seed the registry with sessions found at startup. Sessions come newest
/// process first; the first to name a pane owns it. Each owner takes one pane
/// reading for both its state and its permission mode; others keep what
/// discovery gave them.
// @spec SESS-011, SESS-028, DISC-017
pub fn register_discovered(state: &AppState, sessions: Vec<Session>) {
    let (reader, mut sessions) = {
        let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
        let mut kept = Vec::new();
        let mut claimed = std::collections::HashSet::new();
        for session in sessions {
            if guard.sessions.contains_key(&session.session_id) {
                continue;
            }
            let owns = match &session.tmux_pane {
                Some(pane) if claimed.insert(pane.clone()) => {
                    claim_pane(&mut guard, pane, &session.session_id, session.pid)
                }
                _ => false,
            };
            kept.push((session, owns));
        }
        (guard.pane_reader.clone(), kept)
    };

    let readings: Vec<Option<PaneReading>> = std::thread::scope(|scope| {
        let handles: Vec<_> = sessions
            .iter()
            .map(|(s, owns)| {
                let reader = &reader;
                s.tmux_pane
                    .as_deref()
                    .filter(|_| *owns)
                    .map(|pane| scope.spawn(move || reader(pane)))
            })
            .collect();
        handles
            .into_iter()
            .map(|h| {
                h.map(|h| {
                    h.join()
                        .unwrap_or(PaneReading::Unreadable(UnreadableReason::CaptureFailed))
                })
            })
            .collect()
    });

    for ((session, _), reading) in sessions.iter_mut().zip(readings) {
        if let Some(PaneReading::Readable(c)) = reading {
            if let Some(state) = c.state {
                session.current_state = Some(state.to_string());
            }
            if let Some(mode) = c.permission_mode {
                session.permission_mode = Some(mode.to_string());
            }
        }
    }

    let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
    for (session, _) in sessions {
        guard
            .sessions
            .entry(session.session_id.clone())
            .or_insert(session);
    }
}

/// Exposed helpers for integration tests.
pub mod testing {
    use super::*;

    /// Run the apply phase alone with transcript-sourced updates of
    /// `(session_id, new_state, mtime)`, as if the session had been removed
    /// or changed after the poller's snapshot.
    pub fn apply_state_updates_pub(state: &AppState, updates: Vec<(String, String, String)>) {
        let decisions = updates
            .into_iter()
            .map(|(id, new_state, mtime)| Decision {
                session_id: id,
                source: StateSource::Transcript,
                fallback: Some(Fallback::NoPane),
                new_state: Some(new_state),
                new_mode: None,
                shown_branch: None,
                branch_missing: false,
                mtime_rfc3339: Some(mtime),
                newest_uuid: Err(ReadNotCompleted),
                had_owned_pane: false,
                read_pane: None,
                unrecognised: false,
                unreadable_streak: 0,
                snapshot_at: std::time::Instant::now(),
            })
            .collect();
        apply_decisions(state, decisions);
    }
}
