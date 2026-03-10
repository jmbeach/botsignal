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
    let session = Session {
        session_id: req.session_id.clone(),
        transcript_path: req.transcript_path,
        cwd: req.cwd,
        permission_mode: req.permission_mode,
        tmux_pane: req.tmux_pane,
        terminal_app: req.terminal_app,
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

    // Extract what we need from state, then drop the lock before calling resolve_tmux_context
    let (terminal_app, pane_for_subtitle) = {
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

        (terminal_app, req.tmux_pane.clone())
    };
    // Lock is dropped here — resolve_tmux_context spawns a subprocess and should not hold it

    let subtitle = pane_for_subtitle.as_deref().and_then(|pane_id| {
        let ctx = crate::tmux::resolve_tmux_context(pane_id)?;
        if ctx.window_name.is_empty() {
            Some(ctx.session_name)
        } else {
            Some(format!("{} [{}]", ctx.session_name, ctx.window_name))
        }
    });

    // Clone the Arc<dyn Notifier> so we can call send() without holding the state lock
    let notifier = {
        let s = lock_state(&state);
        s.notifier.clone()
    };

    notifier.send(
        &req.title,
        subtitle.as_deref(),
        &req.message,
        req.tmux_pane.as_deref(),
        &terminal_app,
    );

    Ok(Json(NotifyResponse { subtitle }))
}
