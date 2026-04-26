use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Arc;

use axum::Json;
use axum::extract::{FromRequest, Path, Query, State};
use axum::extract::ws::WebSocketUpgrade;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Extension;
use tracing::{debug, info};

use crate::models::*;
use crate::process_discovery::{read_last_lines, read_last_message_uuid, resolve_git_branch};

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

pub async fn session_add(
    State(state): State<AppState>,
    Json(req): Json<SessionAddRequest>,
) -> StatusCode {
    info!(session_id = %req.session_id, "POST /session-add");
    debug!(?req, "session-add request details");
    let permission_mode = req.permission_mode.or_else(|| {
        req.transcript_path
            .as_deref()
            .and_then(crate::process_discovery::parse_permission_mode)
    });
    let branch = req.cwd.as_deref().and_then(resolve_git_branch);
    let (tmux_session_name, tmux_window_name) = req
        .tmux_pane
        .as_deref()
        .and_then(crate::tmux::resolve_tmux_context)
        .map(|ctx| (Some(ctx.session_name), Some(ctx.window_name)))
        .unwrap_or((None, None));
    let current_state = req
        .transcript_path
        .as_deref()
        .map(crate::process_discovery::infer_session_state)
        .unwrap_or_else(|| "active".to_string());
    let last_state_change_message_uuid = req
        .transcript_path
        .as_deref()
        .and_then(|p| crate::process_discovery::read_last_message_uuid(std::path::Path::new(p)));
    let session = Session {
        session_id: req.session_id.clone(),
        transcript_path: req.transcript_path,
        cwd: req.cwd,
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
    };
    let mut s = lock_state(&state);
    s.sessions.insert(req.session_id, session.clone());
    s.broadcast(StateEvent::SessionAdded { session });
    StatusCode::OK
}

pub async fn session_remove(
    State(state): State<AppState>,
    Json(req): Json<SessionRemoveRequest>,
) -> StatusCode {
    info!(session_id = %req.session_id, "POST /session-remove");
    debug!(?req, "session-remove request details");
    let mut s = lock_state(&state);
    if s.sessions.remove(&req.session_id).is_some() {
        s.broadcast(StateEvent::SessionRemoved { session_id: req.session_id });
    }
    StatusCode::OK
}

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

        let terminal_app = s
            .sessions
            .get(&req.session_id)
            .and_then(|session| session.terminal_app.as_ref())
            .filter(|app| *app != "tmux") // "tmux" is informational only, not a real app to activate
            .cloned()
            .unwrap_or_else(|| s.terminal_app.clone());

        (terminal_app, req.tmux_pane.clone(), s.tmux_resolver.clone(), s.platform.clone())
    };
    // Lock is dropped here — tmux_resolver may spawn a subprocess and should not hold it

    let subtitle = pane_for_subtitle.as_deref().and_then(|pane_id| {
        let ctx = tmux_resolver(pane_id)?;
        if ctx.window_name.is_empty() {
            Some(ctx.session_name)
        } else {
            Some(format!("{} [{}]", ctx.session_name, ctx.window_name))
        }
    });

    // Resolve notification sound from settings
    let sound = crate::settings::get_sound_for_type(
        &crate::settings::config_path(),
        req.notification_type.as_deref(),
    );

    // Check if the user is already looking at the pane — if so, skip the notification.
    let suppressed = platform.should_suppress_notification(
        req.tmux_pane.as_deref(),
        &terminal_app,
    );

    if suppressed {
        info!(session_id = %req.session_id, "notification suppressed — pane is focused");
    } else {
        platform.send_notification(
            &req.title,
            subtitle.as_deref(),
            &req.message,
            &req.session_id,
            req.tmux_pane.as_deref(),
            &terminal_app,
            sound.as_deref(),
        );
    }

    let new_state = match req.notification_type.as_deref() {
        Some("stop") => "idle",
        Some("permission_prompt") => "waiting_for_permission",
        _ => "waiting_for_user",
    };

    let transcript_path_for_anchor: Option<String> = {
        let s = lock_state(&state);
        match s.sessions.get(&req.session_id) {
            Some(session) if session.current_state.as_deref() != Some(new_state) => {
                session.transcript_path.clone()
            }
            _ => None,
        }
    };

    let new_anchor = transcript_path_for_anchor
        .as_deref()
        .and_then(|p| read_last_message_uuid(std::path::Path::new(p)));

    {
        let mut s = lock_state(&state);
        if let Some(session) = s.sessions.get_mut(&req.session_id) {
            let actually_changed = session.current_state.as_deref() != Some(new_state);
            session.current_state = Some(new_state.to_string());
            session.last_updated = Some(chrono::Utc::now().to_rfc3339());
            if actually_changed {
                session.last_state_change_message_uuid = new_anchor;
            }
            s.broadcast(StateEvent::StateChanged {
                session_id: req.session_id.clone(),
                state: new_state.to_string(),
            });
        }
    }

    Ok(Json(NotifyResponse { subtitle }))
}

#[derive(Debug, serde::Deserialize)]
pub struct NavigateRequest {
    pub session_id: String,
}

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

const VALID_STATES: &[&str] = &["active", "idle", "waiting_for_user", "waiting_for_permission"];

pub async fn state_update(
    State(state): State<AppState>,
    Json(req): Json<StateUpdateRequest>,
) -> StatusCode {
    info!(session_id = %req.session_id, state = %req.state, "POST /state-update");
    if !VALID_STATES.contains(&req.state.as_str()) {
        return StatusCode::BAD_REQUEST;
    }
    let transcript_path_for_anchor: Option<String> = {
        let s = lock_state(&state);
        match s.sessions.get(&req.session_id) {
            Some(session) if session.current_state.as_deref() != Some(req.state.as_str()) => {
                session.transcript_path.clone()
            }
            Some(_) => None,
            None => return StatusCode::NOT_FOUND,
        }
    };

    let new_anchor = transcript_path_for_anchor
        .as_deref()
        .and_then(|p| read_last_message_uuid(std::path::Path::new(p)));

    let mut s = lock_state(&state);
    match s.sessions.get_mut(&req.session_id) {
        Some(session) => {
            let actually_changed = session.current_state.as_deref() != Some(req.state.as_str());
            session.current_state = Some(req.state.clone());
            session.last_updated = Some(chrono::Utc::now().to_rfc3339());
            if actually_changed {
                session.last_state_change_message_uuid = new_anchor;
            }
            s.broadcast(StateEvent::StateChanged { session_id: req.session_id, state: req.state });
            StatusCode::OK
        }
        None => StatusCode::NOT_FOUND,
    }
}

pub async fn pin(
    State(state): State<AppState>,
    Json(req): Json<PinRequest>,
) -> StatusCode {
    info!(session_id = %req.session_id, pinned = %req.pinned, "POST /pin");
    let mut s = lock_state(&state);
    match s.sessions.get_mut(&req.session_id) {
        Some(session) => {
            session.pinned = req.pinned;
            let current_state = session.current_state.clone().unwrap_or_else(|| "unknown".to_string());
            s.broadcast(StateEvent::StateChanged {
                session_id: req.session_id,
                state: current_state,
            });
            StatusCode::OK
        }
        None => StatusCode::NOT_FOUND,
    }
}

/// Response body for GET /sessions/:session_id/messages-since-state-change
#[derive(Debug, Clone, serde::Serialize)]
pub struct MessagesSinceStateChangeResponse {
    pub session_id: String,
    pub anchor_uuid: Option<String>,
    pub anchor_found: bool,
    pub messages: Vec<serde_json::Value>,
}

/// @spec MSGS-001: GET /sessions/:session_id/messages-since-state-change
pub async fn messages_since_state_change(
    State(state): State<AppState>,
    Path(session_id): Path<String>,
) -> Result<Json<MessagesSinceStateChangeResponse>, StatusCode> {
    info!(session_id = %session_id, "GET /sessions/:session_id/messages-since-state-change");

    // Snapshot what we need under the lock, then drop it before file I/O.
    let (transcript_path, anchor_uuid) = {
        let s = lock_state(&state);
        let session = match s.sessions.get(&session_id) {
            Some(sess) => sess,
            None => return Err(StatusCode::NOT_FOUND),
        };
        (
            session.transcript_path.clone(),
            session.last_state_change_message_uuid.clone(),
        )
    };

    // Read the transcript file (if any). On any failure (missing path, missing
    // file, unreadable) → empty result with anchor_found: false.
    let lines: Vec<serde_json::Value> = match transcript_path
        .as_deref()
        .and_then(|p| std::fs::read_to_string(p).ok())
    {
        Some(content) => content
            .lines()
            .filter_map(|line| {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    return None;
                }
                serde_json::from_str::<serde_json::Value>(trimmed).ok()
            })
            .collect(),
        None => {
            return Ok(Json(MessagesSinceStateChangeResponse {
                session_id,
                anchor_uuid,
                anchor_found: false,
                messages: vec![],
            }));
        }
    };

    match &anchor_uuid {
        None => {
            // No anchor recorded yet → return all transcript entries.
            Ok(Json(MessagesSinceStateChangeResponse {
                session_id,
                anchor_uuid: None,
                anchor_found: false,
                messages: lines,
            }))
        }
        Some(uuid) => {
            // Find the line whose `uuid` field matches; return everything AFTER it.
            let position = lines
                .iter()
                .position(|v| v.get("uuid").and_then(|u| u.as_str()) == Some(uuid.as_str()));
            match position {
                Some(idx) => {
                    let messages: Vec<serde_json::Value> =
                        lines.into_iter().skip(idx + 1).collect();
                    Ok(Json(MessagesSinceStateChangeResponse {
                        session_id,
                        anchor_uuid: Some(uuid.clone()),
                        anchor_found: true,
                        messages,
                    }))
                }
                None => Ok(Json(MessagesSinceStateChangeResponse {
                    session_id,
                    anchor_uuid: Some(uuid.clone()),
                    anchor_found: false,
                    messages: vec![],
                })),
            }
        }
    }
}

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

        if socket.send(Message::Text(snapshot_json.into())).await.is_err() {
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
                    if socket.send(Message::Text(json.to_string().into())).await.is_err() {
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
                        }).to_string()
                    };
                    if socket.send(Message::Text(snapshot_json.into())).await.is_err() {
                        break;
                    }
                }
                Err(RecvError::Closed) => break,
            }
        }
    })
}
