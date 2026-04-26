use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;

use crate::platform::Platform;

/// Events broadcast to WebSocket clients when state changes.
#[derive(Clone, Debug)]
pub enum StateEvent {
    SessionAdded { session: Session },
    SessionRemoved { session_id: String },
    StateChanged { session_id: String, state: String },
    /// Full session update (e.g. from state poller) — includes all details.
    SessionUpdated { session: Session },
}

/// Function type for resolving tmux context from a pane ID.
/// Abstracted so tests can inject a fake instead of calling real tmux commands.
pub type TmuxResolver = Arc<dyn Fn(&str) -> Option<crate::tmux::TmuxContext> + Send + Sync>;

/// Shared application state
pub type AppState = Arc<Mutex<State>>;

pub struct State {
    pub sessions: HashMap<String, Session>,
    pub stale_candidates: HashSet<String>,
    pub terminal_app: String,
    pub platform: Arc<dyn Platform>,
    pub tmux_resolver: TmuxResolver,
    pub broadcast_tx: broadcast::Sender<StateEvent>,
}

impl Default for State {
    fn default() -> Self {
        let config_path = crate::settings::config_path();
        let terminal_app = crate::settings::get_terminal_app(&config_path, None);
        eprintln!(
            "[botsignal] Config: terminal_app={:?}, config_path={:?}",
            terminal_app,
            config_path.display()
        );

        let platform = crate::platform::DefaultPlatform::new(crate::tmux::RealCommandRunner);
        let platform = Arc::new(platform);

        // Spawn the poll loop thread
        let poll_platform = platform.clone();
        std::thread::spawn(move || {
            poll_platform.run_poll_loop();
        });

        let (broadcast_tx, _) = broadcast::channel(100);
        Self {
            sessions: HashMap::new(),
            stale_candidates: HashSet::new(),
            terminal_app,
            platform,
            tmux_resolver: Arc::new(crate::tmux::resolve_tmux_context),
            broadcast_tx,
        }
    }
}

impl State {
    pub fn with_platform(platform: impl Platform + 'static) -> Self {
        let (broadcast_tx, _) = broadcast::channel(100);
        Self {
            sessions: HashMap::new(),
            stale_candidates: HashSet::new(),
            terminal_app: "Terminal".to_string(),
            platform: Arc::new(platform),
            tmux_resolver: Arc::new(|_| None),
            broadcast_tx,
        }
    }

    /// Broadcast a state event. Ignores errors when there are no active receivers.
    pub fn broadcast(&self, event: StateEvent) {
        let _ = self.broadcast_tx.send(event);
    }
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
    #[serde(default)]
    pub terminal_app: Option<String>,
    #[serde(default)]
    pub current_state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_lines: Option<Vec<serde_json::Value>>,
    #[serde(default)]
    pub last_updated: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tmux_session_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tmux_window_name: Option<String>,
    #[serde(default)]
    pub pinned: bool,
    /// UUID of the last transcript message observed at the moment this
    /// session's `current_state` last changed. Updated by every code path
    /// that mutates `current_state` (the `/notify` and `/state-update`
    /// handlers, and the state poller's inference loop). `None` when the
    /// transcript had no uuid-bearing entries at the time of the flip.
    ///
    /// Always serialized (possibly as `null`) so clients can rely on the
    /// key being present in `GET /status` responses.
    #[serde(default)]
    pub last_state_change_message_uuid: Option<String>,
}

/// Request body for POST /pin
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PinRequest {
    pub session_id: String,
    pub pinned: bool,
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
    #[serde(default)]
    pub terminal_app: Option<String>,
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

/// Request body for POST /state-update
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StateUpdateRequest {
    pub session_id: String,
    pub state: String,
}

/// Response body for GET /status
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusResponse {
    pub claudes: Vec<Session>,
}
