use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Trait for sending desktop notifications, mockable in tests.
pub trait Notifier: Send + Sync + 'static {
    fn send(&self, title: &str, subtitle: Option<&str>, message: &str);
}

/// Real notifier that sends macOS notifications.
pub struct MacNotifier;

impl Notifier for MacNotifier {
    fn send(&self, title: &str, subtitle: Option<&str>, message: &str) {
        let bundle = mac_notification_sys::get_bundle_identifier_or_default("Terminal");
        let app_ok = match mac_notification_sys::set_application(&bundle) {
            Ok(_) => true,
            Err(mac_notification_sys::error::Error::Application(
                mac_notification_sys::error::ApplicationError::AlreadySet(_),
            )) => true,
            Err(e) => {
                eprintln!(
                    "Failed to set notification application (bundle={}): {:?}",
                    bundle, e
                );
                false
            }
        };
        if app_ok {
            if let Err(e) = mac_notification_sys::send_notification(title, subtitle, message, None)
            {
                eprintln!("Failed to send notification: {:?}", e);
            }
        }
    }
}

/// No-op notifier for tests.
pub struct NoopNotifier;

impl Notifier for NoopNotifier {
    fn send(&self, _title: &str, _subtitle: Option<&str>, _message: &str) {}
}

/// Shared application state
pub type AppState = Arc<Mutex<State>>;

pub struct State {
    pub sessions: HashMap<String, Session>,
    pub notifier: Box<dyn Notifier>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            sessions: HashMap::new(),
            notifier: Box::new(MacNotifier),
        }
    }
}

impl State {
    pub fn with_notifier(notifier: impl Notifier) -> Self {
        Self {
            sessions: HashMap::new(),
            notifier: Box::new(notifier),
        }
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
