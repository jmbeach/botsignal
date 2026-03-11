use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use tracing::{debug, info};

use crate::models::*;

fn lock_state(state: &AppState) -> std::sync::MutexGuard<'_, crate::models::State> {
    state.lock().unwrap_or_else(|e| {
        eprintln!("[claudewatch] Recovered poisoned mutex in route handler");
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
    let session = Session {
        session_id: req.session_id.clone(),
        transcript_path: req.transcript_path,
        cwd: req.cwd,
        permission_mode,
        tmux_pane: req.tmux_pane,
        terminal_app: req.terminal_app,
        current_state: Some("active".to_string()),
    };
    let mut s = lock_state(&state);
    s.sessions.insert(req.session_id, session);
    StatusCode::OK
}

pub async fn session_remove(
    State(state): State<AppState>,
    Json(req): Json<SessionRemoveRequest>,
) -> StatusCode {
    info!(session_id = %req.session_id, "POST /session-remove");
    debug!(?req, "session-remove request details");
    let mut s = lock_state(&state);
    s.sessions.remove(&req.session_id);
    StatusCode::OK
}

pub async fn status(State(state): State<AppState>) -> Json<StatusResponse> {
    info!("GET /status");
    let s = lock_state(&state);
    let claudes: Vec<Session> = s.sessions.values().cloned().collect();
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
    let (terminal_app, pane_for_subtitle, tmux_resolver) = {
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

        (terminal_app, req.tmux_pane.clone(), s.tmux_resolver.clone())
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

    // Clone the Arc<dyn Notifier> and PendingList so we can work without holding the state lock
    let (notifier, pending_list) = {
        let s = lock_state(&state);
        (s.notifier.clone(), s.pending_list.clone())
    };

    // Dedup: dismiss any existing pending notification for this session before sending the new one.
    // Dropping PendingNotification entries that hold a NotificationHandle will kill the alerter
    // process, dismissing the macOS notification.
    {
        let mut list = pending_list.lock().unwrap_or_else(|e| {
            eprintln!("[claudewatch] Recovered poisoned mutex in notify dedup");
            e.into_inner()
        });
        remove_pending_for_session(&mut list, &req.session_id);
    }

    notifier.send(
        &req.title,
        subtitle.as_deref(),
        &req.message,
        &req.session_id,
        req.tmux_pane.as_deref(),
        &terminal_app,
    );

    // Update session state based on notification type
    {
        let mut s = lock_state(&state);
        if let Some(session) = s.sessions.get_mut(&req.session_id) {
            let new_state = match req.notification_type.as_deref() {
                Some("stop") => "idle",
                Some("permission_prompt") => "waiting_for_permission",
                _ => "waiting_for_user",
            };
            session.current_state = Some(new_state.to_string());
        }
    }

    Ok(Json(NotifyResponse { subtitle }))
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
    let mut s = lock_state(&state);
    match s.sessions.get_mut(&req.session_id) {
        Some(session) => {
            session.current_state = Some(req.state);
            StatusCode::OK
        }
        None => StatusCode::NOT_FOUND,
    }
}
