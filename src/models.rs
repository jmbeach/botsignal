use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Shared application state
pub type AppState = Arc<Mutex<State>>;

#[derive(Debug, Default)]
pub struct State {
    pub sessions: HashMap<String, Session>,
}

/// A tracked Claude session
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub session_id: String,
    #[serde(default)]
    pub transcript_path: Option<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub permission_mode: Option<String>,
    #[serde(default)]
    pub tmux_pane: Option<String>,
}

/// Hook payload received from Claude Code via stdin
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HookPayload {
    pub session_id: String,
    #[serde(default)]
    pub transcript_path: Option<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub permission_mode: Option<String>,
}

/// Request body for session-add (combines hook payload + tmux_pane)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionAddRequest {
    pub session_id: String,
    #[serde(default)]
    pub transcript_path: Option<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub permission_mode: Option<String>,
    #[serde(default)]
    pub tmux_pane: Option<String>,
}

/// Request body for session-remove
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionRemoveRequest {
    pub session_id: String,
}

/// Request body for POST /notify
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotifyRequest {
    pub session_id: String,
    pub message: String,
    pub title: String,
    #[serde(default)]
    pub notification_type: Option<String>,
    #[serde(default)]
    pub tmux_pane: Option<String>,
}

/// Response body for GET /status
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusResponse {
    pub claudes: Vec<Session>,
}
