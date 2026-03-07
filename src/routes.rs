use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use tracing::{debug, info};

use crate::models::*;

pub async fn session_add(
    State(state): State<AppState>,
    Json(req): Json<SessionAddRequest>,
) -> StatusCode {
    info!(session_id = %req.session_id, "POST /session-add");
    debug!(?req, "session-add request details");
    let session = Session {
        session_id: req.session_id.clone(),
        transcript_path: req.transcript_path,
        cwd: req.cwd,
        permission_mode: req.permission_mode,
        tmux_pane: req.tmux_pane,
    };
    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
    s.sessions.insert(req.session_id, session);
    StatusCode::OK
}

pub async fn session_remove(
    State(state): State<AppState>,
    Json(req): Json<SessionRemoveRequest>,
) -> StatusCode {
    info!(session_id = %req.session_id, "POST /session-remove");
    debug!(?req, "session-remove request details");
    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
    s.sessions.remove(&req.session_id);
    StatusCode::OK
}

pub async fn status(State(state): State<AppState>) -> Json<StatusResponse> {
    info!("GET /status");
    let s = state.lock().unwrap_or_else(|e| e.into_inner());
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

    let s = state.lock().unwrap_or_else(|e| e.into_inner());
    if !s.sessions.contains_key(&req.session_id) {
        info!(session_id = %req.session_id, "rejected notify for unknown session");
        return Err(StatusCode::NOT_FOUND);
    }

    let subtitle = req.tmux_pane.as_deref().and_then(|pane_id| {
        let ctx = crate::tmux::resolve_tmux_context(pane_id)?;
        if ctx.window_name.is_empty() {
            Some(ctx.session_name)
        } else {
            Some(format!("{} [{}]", ctx.session_name, ctx.window_name))
        }
    });

    s.notifier
        .send(&req.title, subtitle.as_deref(), &req.message);

    Ok(Json(NotifyResponse { subtitle }))
}
