use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;

use crate::models::*;

pub async fn session_add(
    State(state): State<AppState>,
    Json(req): Json<SessionAddRequest>,
) -> StatusCode {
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
    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
    s.sessions.remove(&req.session_id);
    StatusCode::OK
}

pub async fn status(State(state): State<AppState>) -> Json<StatusResponse> {
    let s = state.lock().unwrap_or_else(|e| e.into_inner());
    let claudes: Vec<Session> = s.sessions.values().cloned().collect();
    Json(StatusResponse { claudes })
}
