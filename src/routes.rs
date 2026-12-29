use std::collections::HashMap;
use std::io::{self, BufRead, BufReader};
use std::net::IpAddr;
use std::sync::Arc;

use axum::Extension;
use axum::Json;
use axum::extract::ws::WebSocketUpgrade;
use axum::extract::{FromRequest, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use tracing::{debug, info};

use crate::models::*;
use crate::process_discovery::{
    open_transcript, read_last_lines, read_last_message_uuid, report_failed_read,
    resolve_git_branch,
};

fn populate_last_lines(session: &mut Session) {
    if let Some(ref path) = session.transcript_path {
        session.last_lines = read_last_lines(std::path::Path::new(path));
    }
}

fn populate_last_lines_vec(sessions: &mut [Session]) {
    for session in sessions.iter_mut() {
        populate_last_lines(session);
    }
}

fn lock_state(state: &AppState) -> std::sync::MutexGuard<'_, crate::models::State> {
    state.lock().unwrap_or_else(|e| {
        eprintln!("[botsignal] Recovered poisoned mutex in route handler");
        e.into_inner()
    })
}

// @spec REG-036
pub async fn session_add(
    State(state): State<AppState>,
    Json(req): Json<SessionAddRequest>,
) -> StatusCode {
    // Run as its own task: if the client disconnects, axum drops this
    // handler, but the registration still finishes and the pane it claimed
    // is never left with an unsaved owner.
    tokio::spawn(register_session(state, req))
        .await
        .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR)
}

// @spec REG-005, REG-006, REG-007, REG-008, REG-009, REG-010, REG-011, REG-012, REG-024, REG-032, REG-033, SESS-003, SESS-028, WS-003
async fn register_session(state: AppState, req: SessionAddRequest) -> StatusCode {
    info!(session_id = %req.session_id, "POST /session-add");
    debug!(?req, "session-add request details");
    // Claim the pane before reading it, so the reading belongs to this
    // session. The capture and the tmux context lookup run subprocesses, so
    // they run off the async workers.
    let continues_session = matches!(req.source.as_deref(), Some("resume" | "clear"));
    let (arrival, claim) = {
        let mut s = lock_state(&state);
        s.registrations += 1;
        let claim = req.tmux_pane.clone().map(|pane| {
            let owns = crate::state_poller::claim_pane(&mut s, &pane, &req.session_id, req.pid);
            (pane, owns, s.pane_reader.clone())
        });
        let arrival = Arrival {
            number: s.registrations,
            at: std::time::Instant::now(),
            continues_session,
        };
        (arrival, claim)
    };
    let pane_lookup = match claim {
        Some((pane, owns, reader)) => tokio::task::spawn_blocking(move || {
            let reading = owns.then(|| reader(&pane));
            let context = crate::tmux::resolve_tmux_context(&pane);
            (reading, context)
        })
        .await
        .ok(),
        None => None,
    };
    let pane_reading = pane_lookup.as_ref().and_then(|(reading, _)| *reading);
    let permission_mode = req.permission_mode.or_else(|| {
        pane_reading
            .and_then(|r| r.permission_mode())
            .map(str::to_string)
    });
    let branch = req.cwd.as_deref().and_then(resolve_git_branch);
    let (tmux_session_name, tmux_window_name) = pane_lookup
        .and_then(|(_, context)| context)
        .map(|ctx| (Some(ctx.session_name), Some(ctx.window_name)))
        .unwrap_or((None, None));
    let current_state = pane_reading
        .and_then(|r| r.state())
        .map(str::to_string)
        .or_else(|| {
            req.transcript_path
                .as_deref()
                .map(crate::process_discovery::infer_session_state)
        })
        .unwrap_or_else(|| "active".to_string());
    let last_state_change_message_uuid = req
        .transcript_path
        .as_deref()
        .and_then(read_last_message_uuid);
    let session = Session {
        session_id: req.session_id.clone(),
        transcript_path: req.transcript_path,
        cwd: req.cwd,
        pid: req.pid,
        permission_mode,
        tmux_pane: req.tmux_pane,
        terminal_app: req.terminal_app,
        current_state: Some(current_state),
        last_lines: None,
        last_updated: Some(chrono::Utc::now().to_rfc3339()),
        branch,
        tmux_session_name,
        tmux_window_name,
        pinned: false,
        last_state_change_message_uuid,
        prev_state_change_message_uuid: None,
    };
    store_registered(&mut lock_state(&state), session, arrival);
    StatusCode::OK
}

/// Store a newly registered session, replacing the sessions on its pane that
/// are known to have ended and taking over the pin of the one it follows. One
/// that was already registered keeps its own pin and state-change anchors, and
/// the state of a hook handled since the request arrived.
/// A shared pid alone doesn't show that one session follows another: a Claude
/// started directly by another reports the outer one's pid, so the new session
/// must also say that it continues one. A session that has changed panes gives
/// up the one it left. The caller holds the lock throughout, so no reader sees
/// both sessions.
// @spec REG-028, REG-037, REG-038, REG-039, REG-040, REG-041, REG-042, REG-043, REG-044, REG-046, SESS-001, SESS-037, SESS-045, SESS-046, SESS-047, SESS-048, SESS-049, WS-029
fn store_registered(s: &mut crate::models::State, mut session: Session, arrival: Arrival) {
    if let Some(pane) = session.tmux_pane.clone() {
        let newer = s.sessions.values().find(|other| {
            other.session_id != session.session_id
                && other.tmux_pane.as_deref() == Some(pane.as_str())
                && other.pid.is_some()
                && other.pid == session.pid
                && s.arrivals
                    .get(&other.session_id)
                    .is_some_and(|other| other.continues_session && other.number > arrival.number)
        });
        if let Some(newer) = newer {
            info!(
                session_id = %session.session_id,
                newer_session_id = %newer.session_id,
                tmux_pane = %pane,
                "session not stored: its process has moved on to a newer session"
            );
            return;
        }

        let owns_pane = s.tracking.owner_of(&pane) == Some(session.session_id.as_str());
        if let Some(pid) = session.pid {
            session.pinned = arrival.continues_session && s.held_pins.remove(&(pane.clone(), pid));
            if owns_pane {
                s.held_pins
                    .retain(|(held_pane, held_pid)| *held_pane != pane || *held_pid == pid);
            }
        }

        let ended: Vec<(String, bool)> = s
            .sessions
            .values()
            .filter(|old| old.session_id != session.session_id)
            .filter(|old| old.tmux_pane.as_deref() == Some(pane.as_str()))
            .filter_map(|old| {
                let old_pid = old.pid?;
                let arrived_later = s
                    .arrivals
                    .get(&old.session_id)
                    .is_some_and(|old| old.number > arrival.number);
                let continued =
                    arrival.continues_session && session.pid == Some(old_pid) && !arrived_later;
                (continued || !(s.process_alive)(old_pid))
                    .then(|| (old.session_id.clone(), continued && old.pinned))
            })
            .collect();
        for (old_id, passes_on_pin) in ended {
            session.pinned |= passes_on_pin;
            info!(
                session_id = %old_id,
                new_session_id = %session.session_id,
                tmux_pane = %pane,
                "removed ended session: a new session registered on its pane"
            );
            s.remove_session(&old_id);
        }
    }

    // A session registering again keeps what the request cannot say: its pin and
    // its state-change anchors.
    if let Some(record) = s.sessions.get(&session.session_id) {
        session.pinned |= record.pinned;
        session
            .prev_state_change_message_uuid
            .clone_from(&record.prev_state_change_message_uuid);
        session
            .last_state_change_message_uuid
            .clone_from(&record.last_state_change_message_uuid);
        // The registration's own reading may predate the hook.
        if s.tracking
            .hook_handled_since(&session.session_id, arrival.at)
        {
            if session.current_state != record.current_state {
                debug!(
                    session_id = %session.session_id,
                    discarded_state = ?session.current_state,
                    kept_state = ?record.current_state,
                    "registration kept the state of a hook handled while it was under way"
                );
            }
            session.current_state.clone_from(&record.current_state);
        }
        if record.tmux_pane != session.tmux_pane {
            s.tracking.forget_pane_readings(&session.session_id);
        }
    }
    s.tracking
        .release_other_panes(&session.session_id, session.tmux_pane.as_deref());

    s.stale_candidates.remove(&session.session_id);
    s.tracking.record_write(&session.session_id);
    s.arrivals.insert(session.session_id.clone(), arrival);
    s.sessions
        .insert(session.session_id.clone(), session.clone());
    s.broadcast(StateEvent::SessionAdded { session });
}

// @spec REG-013, REG-014, REG-034, REG-045, SESS-030, WS-004
pub async fn session_remove(
    State(state): State<AppState>,
    Json(req): Json<SessionRemoveRequest>,
) -> StatusCode {
    info!(session_id = %req.session_id, "POST /session-remove");
    debug!(?req, "session-remove request details");
    let mut s = lock_state(&state);
    // `/resume` and `/clear` end a session and start another in the same
    // process, so its pin waits for the one that may follow.
    if let Some(removed) = s.remove_session(&req.session_id)
        && removed.pinned
        && let (Some(pane), Some(pid)) = (removed.tmux_pane, removed.pid)
    {
        s.held_pins.insert((pane, pid));
    }
    StatusCode::OK
}

// @spec REG-016, REG-017, REG-018, REG-019, REG-020
pub async fn status(State(state): State<AppState>) -> Json<StatusResponse> {
    info!("GET /status");
    let s = lock_state(&state);
    let mut claudes: Vec<Session> = s.sessions.values().cloned().collect();
    drop(s);
    populate_last_lines_vec(&mut claudes);
    debug!(session_count = claudes.len(), "status response");
    Json(StatusResponse { claudes })
}

/// Response body for POST /notify
#[derive(Debug, Clone, serde::Serialize)]
pub struct NotifyResponse {
    pub subtitle: Option<String>,
}

// @spec NOTIF-002, NOTIF-003, NOTIF-004, NOTIF-005, NOTIF-006, NOTIF-007, NOTIF-008, NOTIF-009, NOTIF-010, NOTIF-011, NOTIF-014, NOTIF-018, NOTIF-019, NOTIF-020, NOTIF-022, NOTIF-023, NOTIF-024, SESS-001, SESS-010, REG-024, WS-007, SESS-025
pub async fn notify(
    State(state): State<AppState>,
    Json(req): Json<NotifyRequest>,
) -> Result<Json<NotifyResponse>, StatusCode> {
    info!(session_id = %req.session_id, notification_type = ?req.notification_type, "POST /notify");
    debug!(?req, "notify request details");

    // Extract what we need from state, then drop the lock before calling tmux_resolver
    let (terminal_app, pane_for_subtitle, tmux_resolver, platform) = {
        let s = lock_state(&state);
        if !s.sessions.contains_key(&req.session_id) {
            info!(session_id = %req.session_id, "rejected notify for unknown session");
            return Err(StatusCode::NOT_FOUND);
        }

        let terminal_app = crate::notify::effective_terminal_app(&s, &req.session_id);

        (
            terminal_app,
            req.tmux_pane.clone(),
            s.tmux_resolver.clone(),
            s.platform.clone(),
        )
    };
    // Lock is dropped here — tmux_resolver may spawn a subprocess and should not hold it

    let subtitle = crate::notify::subtitle_for(&tmux_resolver, pane_for_subtitle.as_deref());

    // Resolve notification sound from settings
    let sound = crate::settings::get_sound_for_type(
        &crate::settings::config_path(),
        req.notification_type.as_deref(),
    );

    let new_state = state_for_notification_type(req.notification_type.as_deref());

    // Hooks always send (or dismiss, when the pane is focused): the platform
    // replaces whatever notification is showing for the session.
    crate::notify::dispatch(
        platform.as_ref(),
        &crate::notify::Outgoing {
            title: &req.title,
            subtitle: subtitle.as_deref(),
            message: &req.message,
            session_id: &req.session_id,
            tmux_pane: req.tmux_pane.as_deref(),
            terminal_app: &terminal_app,
            sound: sound.as_deref(),
            state: new_state,
        },
        crate::notify::IfShowing::Replace,
    );

    // Compare-and-retry: only pay the transcript-read cost (a full linear
    // file scan) when a snapshot taken under the lock indicates a real
    // transition is happening — this endpoint is called on the vast majority
    // of hook events where the state doesn't actually change. We verify the
    // snapshot is still current before applying; if another writer raced us,
    // we loop and recompute rather than trusting a stale read, which closes
    // the TOCTOU window without paying the read cost on every call.
    loop {
        let (observed_state, transcript_path_opt) = {
            let s = lock_state(&state);
            match s.sessions.get(&req.session_id) {
                Some(session) => (
                    session.current_state.clone(),
                    session.transcript_path.clone(),
                ),
                None => break,
            }
        };

        let is_transition = observed_state.as_deref() != Some(new_state);

        if !is_transition {
            let mut s = lock_state(&state);
            match s.sessions.get_mut(&req.session_id) {
                Some(session) if session.current_state == observed_state => {
                    session.current_state = Some(new_state.to_string());
                    session.last_updated = Some(chrono::Utc::now().to_rfc3339());
                    s.broadcast(StateEvent::StateChanged {
                        session_id: req.session_id.clone(),
                        state: new_state.to_string(),
                    });
                    s.tracking.record_hook(&req.session_id);
                    break;
                }
                Some(_) => continue, // state moved under us — retry with a fresh snapshot
                None => break,
            }
        }

        let new_last_anchor: Option<String> = transcript_path_opt
            .as_deref()
            .and_then(read_last_message_uuid);

        let mut s = lock_state(&state);
        match s.sessions.get_mut(&req.session_id) {
            Some(session) if session.current_state == observed_state => {
                let prior_last = session.last_state_change_message_uuid.clone();
                session.prev_state_change_message_uuid = prior_last;
                session.last_state_change_message_uuid = new_last_anchor;
                session.current_state = Some(new_state.to_string());
                session.last_updated = Some(chrono::Utc::now().to_rfc3339());
                s.broadcast(StateEvent::StateChanged {
                    session_id: req.session_id.clone(),
                    state: new_state.to_string(),
                });
                // Under the same lock as the write, so the poller cannot
                // overwrite the hook's state before the window starts.
                s.tracking.record_hook(&req.session_id);
                break;
            }
            Some(_) => continue, // state moved under us — retry with a fresh snapshot
            None => break,
        }
    }

    Ok(Json(NotifyResponse { subtitle }))
}

#[derive(Debug, serde::Deserialize)]
pub struct NavigateRequest {
    pub session_id: String,
}

// @spec REG-029, REG-030, REG-031
pub async fn navigate(
    State(state): State<AppState>,
    Json(req): Json<NavigateRequest>,
) -> StatusCode {
    info!(session_id = %req.session_id, "POST /navigate");

    let (terminal_app, tmux_pane, platform) = {
        let s = lock_state(&state);
        let session = match s.sessions.get(&req.session_id) {
            Some(session) => session,
            None => return StatusCode::NOT_FOUND,
        };
        let pane = match session.tmux_pane.clone() {
            Some(p) => p,
            None => return StatusCode::UNPROCESSABLE_ENTITY,
        };
        let app = session
            .terminal_app
            .as_ref()
            .filter(|a| *a != "tmux")
            .cloned()
            .unwrap_or_else(|| s.terminal_app.clone());
        (app, pane, s.platform.clone())
    };

    if let Err(e) = platform.navigate_to_pane(&terminal_app, &tmux_pane) {
        tracing::warn!(terminal_app = %terminal_app, tmux_pane = %tmux_pane, error = %e, "navigate_to_pane failed");
    }

    StatusCode::OK
}

/// The state a `POST /notify` of the given `notification_type` moves its
/// session to, which is also the state its notification announces.
// @spec SESS-005, SESS-006, SESS-007
pub fn state_for_notification_type(notification_type: Option<&str>) -> &'static str {
    match notification_type {
        Some("stop" | "idle_prompt" | "auth_success") => "idle",
        Some("permission_prompt") => "waiting_for_permission",
        _ => "waiting_for_user",
    }
}

/// The values `current_state` may take (SESS-002).
pub const VALID_STATES: &[&str] = &[
    "active",
    "idle",
    "waiting_for_user",
    "waiting_for_permission",
];

// @spec SESS-001, SESS-008, SESS-009, SESS-010, SESS-042, REG-024, WS-006, SESS-025
pub async fn state_update(
    State(state): State<AppState>,
    Json(req): Json<StateUpdateRequest>,
) -> StatusCode {
    info!(session_id = %req.session_id, state = %req.state, "POST /state-update");
    if !VALID_STATES.contains(&req.state.as_str()) {
        return StatusCode::BAD_REQUEST;
    }

    // Compare-and-retry: only pay the transcript-read cost (a full linear
    // file scan) when a snapshot taken under the lock indicates a real
    // transition is happening — this endpoint fires on nearly every hook
    // event (UserPromptSubmit, PreToolUse) and is idempotent the vast
    // majority of the time. We verify the snapshot is still current before
    // applying; if another writer raced us, we loop and recompute rather
    // than trusting a stale read, which closes the TOCTOU window without
    // paying the read cost on every call.
    loop {
        let (exists, observed_state, transcript_path_opt) = {
            let s = lock_state(&state);
            match s.sessions.get(&req.session_id) {
                Some(session) => (
                    true,
                    session.current_state.clone(),
                    session.transcript_path.clone(),
                ),
                None => (false, None, None),
            }
        };

        if !exists {
            return StatusCode::NOT_FOUND;
        }

        let is_transition = observed_state.as_deref() != Some(req.state.as_str());

        if !is_transition {
            let mut s = lock_state(&state);
            match s.sessions.get_mut(&req.session_id) {
                Some(session) if session.current_state == observed_state => {
                    session.current_state = Some(req.state.clone());
                    session.last_updated = Some(chrono::Utc::now().to_rfc3339());
                    s.broadcast(StateEvent::StateChanged {
                        session_id: req.session_id.clone(),
                        state: req.state.clone(),
                    });
                    s.tracking.record_hook(&req.session_id);
                    return StatusCode::OK;
                }
                Some(_) => continue, // state moved under us — retry with a fresh snapshot
                None => return StatusCode::NOT_FOUND,
            }
        }

        let new_last_anchor: Option<String> = transcript_path_opt
            .as_deref()
            .and_then(read_last_message_uuid);

        let written_at;
        {
            let mut s = lock_state(&state);
            match s.sessions.get_mut(&req.session_id) {
                Some(session) if session.current_state == observed_state => {
                    let prior_last = session.last_state_change_message_uuid.clone();
                    session.prev_state_change_message_uuid = prior_last;
                    session.last_state_change_message_uuid = new_last_anchor;
                    session.current_state = Some(req.state.clone());
                    session.last_updated = Some(chrono::Utc::now().to_rfc3339());
                    s.broadcast(StateEvent::StateChanged {
                        session_id: req.session_id.clone(),
                        state: req.state.clone(),
                    });
                    s.tracking.record_hook(&req.session_id);
                    written_at = std::time::Instant::now();
                }
                Some(_) => continue, // state moved under us — retry with a fresh snapshot
                None => return StatusCode::NOT_FOUND,
            }
        }
        if req.state == "active" {
            // The dismissal can run a subprocess: keep it off the async
            // worker, but finish it before answering the hook.
            let st = state.clone();
            let id = req.session_id.clone();
            let _ = tokio::task::spawn_blocking(move || {
                crate::notify::became_active(&st, &id, written_at)
            })
            .await;
        }
        return StatusCode::OK;
    }
}

// @spec REG-021, REG-022, REG-023, REG-027, WS-008
pub async fn pin(State(state): State<AppState>, Json(req): Json<PinRequest>) -> StatusCode {
    info!(session_id = %req.session_id, pinned = %req.pinned, "POST /pin");
    let mut s = lock_state(&state);
    match s.sessions.get_mut(&req.session_id) {
        Some(session) => {
            session.pinned = req.pinned;
            let current_state = session
                .current_state
                .clone()
                .unwrap_or_else(|| "unknown".to_string());
            s.broadcast(StateEvent::StateChanged {
                session_id: req.session_id,
                state: current_state,
            });
            StatusCode::OK
        }
        None => StatusCode::NOT_FOUND,
    }
}

/// Response body for GET /sessions/:session_id/messages-since-state-change.
///
/// `anchor_uuid` is the value of `prev_state_change_message_uuid` used to
/// resolve the window — i.e., the *previous* state-change boundary, not the
/// most recent one. The endpoint returns every transcript JSONL entry after
/// that anchor through end-of-file at fetch time.
#[derive(Debug, Clone, serde::Serialize)]
pub struct MessagesSinceStateChangeResponse {
    pub session_id: String,
    pub anchor_uuid: Option<String>,
    pub anchor_found: bool,
    pub messages: Vec<serde_json::Value>,
}

// @spec MSGS-001, MSGS-002, MSGS-003
pub async fn messages_since_state_change(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
) -> Result<Json<MessagesSinceStateChangeResponse>, StatusCode> {
    info!(session_id = %session_id, "GET /sessions/:id/messages-since-state-change");

    let (transcript_path_opt, prev_anchor) = {
        let s = lock_state(&state);
        match s.sessions.get(&session_id) {
            Some(session) => (
                session.transcript_path.clone(),
                session.prev_state_change_message_uuid.clone(),
            ),
            None => return Err(StatusCode::NOT_FOUND),
        }
    };

    // Read transcript file (if any). Missing or unreadable transcripts result
    // in an empty messages list with anchor_found = false.
    let transcript_lines: Option<Vec<serde_json::Value>> = match transcript_path_opt.as_deref() {
        Some(path) => read_jsonl_entries(path),
        None => None,
    };

    let lines = match transcript_lines {
        Some(l) => l,
        None => {
            return Ok(Json(MessagesSinceStateChangeResponse {
                session_id,
                anchor_uuid: prev_anchor,
                anchor_found: false,
                messages: vec![],
            }));
        }
    };

    // No prev anchor recorded → return all entries with anchor_found=false.
    let prev = match prev_anchor {
        Some(p) => p,
        None => {
            return Ok(Json(MessagesSinceStateChangeResponse {
                session_id,
                anchor_uuid: None,
                anchor_found: false,
                messages: lines,
            }));
        }
    };

    // Scan for the prev anchor; collect everything after it.
    let mut found_at: Option<usize> = None;
    for (i, value) in lines.iter().enumerate() {
        if let Some(uuid) = value.get("uuid").and_then(|u| u.as_str())
            && uuid == prev
        {
            found_at = Some(i);
            break;
        }
    }

    match found_at {
        Some(idx) => {
            let messages = lines.into_iter().skip(idx + 1).collect();
            Ok(Json(MessagesSinceStateChangeResponse {
                session_id,
                anchor_uuid: Some(prev),
                anchor_found: true,
                messages,
            }))
        }
        None => Ok(Json(MessagesSinceStateChangeResponse {
            session_id,
            anchor_uuid: Some(prev),
            anchor_found: false,
            messages: vec![],
        })),
    }
}

/// Returns every entry of a transcript, or `None` if the file cannot be opened
/// or any read of it fails. Either is reported, unless the file does not exist.
// @spec MSGS-004, MSGS-005
fn read_jsonl_entries(path: &str) -> Option<Vec<serde_json::Value>> {
    let path = std::path::Path::new(path);
    let file = open_transcript(path)?;
    parse_entries(BufReader::new(file))
        .inspect_err(|error| report_failed_read(path, error))
        .ok()
}

/// Parses each line of an open transcript, leaving out lines that are not valid
/// UTF-8 or JSON. The first failed read ends it: on a directory every read
/// fails, so trying again would never finish.
/// Takes any source so that tests can make its reads fail.
// @spec MSGS-004, MSGS-006, MSGS-007
pub fn parse_entries<R: BufRead>(mut source: R) -> io::Result<Vec<serde_json::Value>> {
    let mut entries = Vec::new();
    let mut line = Vec::new();
    // Bytes rather than `lines()`, which gives the same kind of error for a line
    // with invalid UTF-8 as for a failed read.
    while source.read_until(b'\n', &mut line)? > 0 {
        if let Ok(entry) = serde_json::from_slice(&line) {
            entries.push(entry);
        }
        line.clear();
    }
    Ok(entries)
}

// @spec WS-010, WS-011, WS-012, WS-013, WS-015, WS-016, WS-017, WS-018, WS-019, WS-020, WS-021, WS-022, WS-023, WS-024, WS-025, WS-026
pub async fn ws_handler(
    State(state): State<AppState>,
    Extension(api_key): Extension<Arc<String>>,
    Extension(bind_addr): Extension<Arc<IpAddr>>,
    Query(params): Query<HashMap<String, String>>,
    req: axum::extract::Request,
) -> Response {
    // Check loopback
    if !bind_addr.is_loopback() {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({"error": "WebSocket endpoint is only available on loopback addresses"})),
        )
            .into_response();
    }

    // Validate token
    let token = params.get("token").map(|s| s.as_str()).unwrap_or("");
    if token != api_key.as_str() {
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({"error": "invalid or missing token"})),
        )
            .into_response();
    }

    // Extract WebSocket upgrade from request
    let ws = match WebSocketUpgrade::from_request(req, &()).await {
        Ok(ws) => ws,
        Err(rejection) => return rejection.into_response(),
    };

    ws.on_upgrade(move |mut socket| async move {
        use axum::extract::ws::Message;
        use tokio::sync::broadcast::error::RecvError;

        // Send initial snapshot
        let (snapshot_json, mut rx) = {
            let s = lock_state(&state);
            let mut claudes: Vec<Session> = s.sessions.values().cloned().collect();
            let rx = s.broadcast_tx.subscribe();
            drop(s);
            populate_last_lines_vec(&mut claudes);
            let snapshot = serde_json::json!({
                "event": "snapshot",
                "data": { "claudes": claudes }
            });
            (snapshot.to_string(), rx)
        };

        if socket
            .send(Message::Text(snapshot_json.into()))
            .await
            .is_err()
        {
            return;
        }

        // Forward broadcast events
        loop {
            match rx.recv().await {
                Ok(event) => {
                    let json = match event {
                        StateEvent::SessionAdded { mut session } => {
                            populate_last_lines(&mut session);
                            serde_json::json!({
                                "event": "session_added",
                                "data": { "session": session }
                            })
                        }
                        StateEvent::SessionRemoved { session_id } => {
                            serde_json::json!({
                                "event": "session_removed",
                                "data": { "session_id": session_id }
                            })
                        }
                        StateEvent::StateChanged { session_id, state } => {
                            serde_json::json!({
                                "event": "state_changed",
                                "data": { "session_id": session_id, "state": state }
                            })
                        }
                        StateEvent::SessionUpdated { mut session } => {
                            populate_last_lines(&mut session);
                            serde_json::json!({
                                "event": "session_updated",
                                "data": { "session": session }
                            })
                        }
                    };
                    if socket
                        .send(Message::Text(json.to_string().into()))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
                Err(RecvError::Lagged(_)) => {
                    // Send fresh snapshot on lag
                    let snapshot_json = {
                        let s = lock_state(&state);
                        let mut claudes: Vec<Session> = s.sessions.values().cloned().collect();
                        drop(s);
                        populate_last_lines_vec(&mut claudes);
                        serde_json::json!({
                            "event": "snapshot",
                            "data": { "claudes": claudes }
                        })
                        .to_string()
                    };
                    if socket
                        .send(Message::Text(snapshot_json.into()))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
                Err(RecvError::Closed) => break,
            }
        }
    })
}
