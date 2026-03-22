use alerter_rs::NotificationHandle;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;

/// Events broadcast to WebSocket clients when state changes.
#[derive(Clone, Debug)]
pub enum StateEvent {
    SessionAdded { session: Session },
    SessionRemoved { session_id: String },
    StateChanged { session_id: String, state: String },
    /// Full session update (e.g. from state poller) — includes all details.
    SessionUpdated { session: Session },
}

/// Trait for sending desktop notifications, mockable in tests.
pub trait Notifier: Send + Sync + 'static {
    fn send(
        &self,
        title: &str,
        subtitle: Option<&str>,
        message: &str,
        session_id: &str,
        pane_id: Option<&str>,
        terminal_app: &str,
    );
}

/// A pending notification awaiting user interaction (click or dismiss).
/// In production, holds a NotificationHandle from alerter_rs.
pub struct PendingNotification {
    pub session_id: String,
    pub pane_id: Option<String>,
    pub terminal_app: String,
    pub handle: Option<NotificationHandle>,
}

/// Shared list of pending notifications, used by both MacNotifier and the polling thread.
pub type PendingList = Arc<Mutex<VecDeque<PendingNotification>>>;

/// Enforce the maximum pending notification limit, dropping the oldest entry if exceeded.
fn enforce_pending_limit(list: &mut VecDeque<PendingNotification>, max: usize) {
    if list.len() >= max {
        eprintln!(
            "[claudewatch] Pending notification limit ({}) reached, dropping oldest",
            max
        );
        list.pop_front();
    }
}

/// Polls pending notification handles for user interaction.
/// When a notification is clicked (@CONTENTCLICKED), executes focus actions.
/// When dismissed (@CLOSED), removes the notification without action.
pub struct NotificationPoller {
    pending: PendingList,
}

impl Default for NotificationPoller {
    fn default() -> Self {
        Self::new()
    }
}

impl NotificationPoller {
    pub fn new() -> Self {
        Self {
            pending: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    /// Get a clone of the pending list Arc for sharing with MacNotifier.
    pub fn pending_list(&self) -> PendingList {
        self.pending.clone()
    }

    /// Maximum number of pending notifications. Oldest entries are dropped when exceeded.
    const MAX_PENDING: usize = 100;

    /// Add a pending notification to be polled for user interaction.
    /// If the pending list exceeds MAX_PENDING, the oldest entry is dropped.
    pub fn add_pending(&self, pane_id: Option<String>, terminal_app: String) {
        let mut pending = self.pending.lock().unwrap_or_else(|e| {
            eprintln!("[claudewatch] Recovered poisoned mutex in add_pending");
            e.into_inner()
        });
        enforce_pending_limit(&mut pending, Self::MAX_PENDING);
        pending.push_back(PendingNotification {
            session_id: String::new(),
            pane_id,
            terminal_app,
            handle: None,
        });
    }

    /// Returns the number of pending notifications.
    pub fn pending_count(&self) -> usize {
        self.pending.lock().unwrap_or_else(|e| {
            eprintln!("[claudewatch] Recovered poisoned mutex in pending_count");
            e.into_inner()
        }).len()
    }

    /// Simulate a notification response for testing purposes.
    /// This is intended for test use only.
    /// Removes the first pending notification. For @CONTENTCLICKED,
    /// in production this would trigger focus actions.
    pub fn simulate_response_for_test(&self, response: &str) -> Option<(Option<String>, String, bool)> {
        let mut pending = self.pending.lock().unwrap_or_else(|e| {
            eprintln!("[claudewatch] Recovered poisoned mutex in simulate_response_for_test");
            e.into_inner()
        });
        let entry = pending.pop_front()?;
        let should_focus = response == "@CONTENTCLICKED";
        Some((entry.pane_id, entry.terminal_app, should_focus))
    }

    /// Spawn the polling thread that checks all pending notification handles.
    /// Runs in a loop, calling try_wait() on each handle, collecting completed
    /// notifications, then releasing the lock before executing focus actions.
    pub fn spawn_polling_thread(&self) {
        let pending = self.pending.clone();
        std::thread::spawn(move || {
            use crate::tmux::{RealCommandRunner, activate_terminal, focus_tmux_pane, frontmost_pid};
            let runner = RealCommandRunner;

            loop {
                // Snapshot frontmost app PID before checking notifications.
                // This must happen before try_wait() because clicking a
                // notification deactivates the terminal, making a later
                // check unreliable.
                let active_pid = frontmost_pid();

                // Phase 1: Collect completed notifications while holding the lock
                let completed: Vec<(Option<String>, String, bool)>;
                let had_pending;
                {
                    let mut list = match pending.lock() {
                        Ok(l) => l,
                        Err(e) => {
                            eprintln!("[claudewatch] Recovered poisoned mutex in polling thread");
                            e.into_inner()
                        }
                    };
                    had_pending = !list.is_empty();
                    let mut done_indices = Vec::new();
                    let mut actions = Vec::new();

                    for (i, entry) in list.iter_mut().enumerate() {
                        let is_done = if let Some(ref mut handle) = entry.handle {
                            match handle.try_wait() {
                                Ok(Some(response)) => {
                                    eprintln!(
                                        "[claudewatch] Notification response: activation_type={:?}",
                                        response.activation_type
                                    );
                                    let should_focus =
                                        response.activation_type == "@CONTENTCLICKED";
                                    actions.push((
                                        entry.pane_id.clone(),
                                        entry.terminal_app.clone(),
                                        should_focus,
                                    ));
                                    true
                                }
                                Ok(None) => false,
                                Err(e) => {
                                    eprintln!(
                                        "[claudewatch] Error polling notification handle: {}",
                                        e
                                    );
                                    true
                                }
                            }
                        } else {
                            false
                        };

                        if is_done {
                            done_indices.push(i);
                        }
                    }

                    // Remove completed entries in reverse so indices remain valid.
                    for &i in done_indices.iter().rev() {
                        list.remove(i);
                    }

                    completed = actions;
                }
                // Lock is dropped here

                // Phase 2: Execute focus actions without holding the lock
                for (pane_id, terminal_app, should_focus) in &completed {
                    if !should_focus {
                        continue;
                    }

                    // Skip focus actions if the user is already on the correct pane
                    let activator = crate::tmux::RealNativeAppActivator;
                    if crate::tmux::should_suppress_notification(
                        pane_id.as_deref(),
                        terminal_app,
                        &runner,
                        &activator,
                        active_pid,
                    ) {
                        tracing::info!(
                            terminal = %terminal_app,
                            pane = ?pane_id,
                            "Click focus skipped — pane is already focused"
                        );
                        continue;
                    }

                    let click_start = std::time::Instant::now();
                    tracing::debug!(
                        terminal = %terminal_app,
                        pane = ?pane_id,
                        "Click detected, activating"
                    );
                    if let Err(e) = activate_terminal(terminal_app, &runner, &activator, active_pid) {
                        eprintln!(
                            "[claudewatch] Failed to activate terminal '{}': {}",
                            terminal_app, e
                        );
                    }
                    tracing::debug!(
                        elapsed = ?click_start.elapsed(),
                        "activate_terminal completed"
                    );
                    if let Some(pane_id) = pane_id {
                        let t1 = std::time::Instant::now();
                        if let Err(e) = focus_tmux_pane(pane_id, &runner) {
                            eprintln!(
                                "[claudewatch] Failed to focus tmux pane '{}': {}",
                                pane_id, e
                            );
                        }
                        tracing::debug!(
                            elapsed = ?t1.elapsed(),
                            "focus_tmux_pane completed"
                        );
                    }
                    tracing::debug!(
                        elapsed = ?click_start.elapsed(),
                        "Total click-to-focus completed"
                    );
                }

                // Adaptive sleep: shorter when actively polling, longer when idle
                let sleep_ms = if had_pending { 100 } else { 500 };
                std::thread::sleep(std::time::Duration::from_millis(sleep_ms));
            }
        });
    }
}

/// Real notifier that sends macOS notifications via alerter_rs.
pub struct MacNotifier {
    pending: PendingList,
}

impl MacNotifier {
    pub fn new(pending: PendingList) -> Self {
        Self { pending }
    }
}

impl Notifier for MacNotifier {
    fn send(
        &self,
        title: &str,
        subtitle: Option<&str>,
        message: &str,
        session_id: &str,
        pane_id: Option<&str>,
        terminal_app: &str,
    ) {
        // Dismiss any existing macOS notification for this session before sending a new one.
        // This uses alerter's --remove flag to clear the notification from Notification Center.
        if let Err(e) = alerter_rs::Alerter::remove(session_id) {
            eprintln!("[claudewatch] Failed to remove old notification for session {}: {:?}", session_id, e);
        }

        let mut alerter = alerter_rs::Alerter::new(message);
        alerter.title(title);
        alerter.group(session_id);
        if let Some(sub) = subtitle {
            alerter.subtitle(sub);
        }

        eprintln!(
            "[claudewatch] Sending notification: title={:?}, pane={:?}, terminal={:?}, group={:?}",
            title, pane_id, terminal_app, session_id
        );

        match alerter.send_async() {
            Ok(handle) => {
                eprintln!("[claudewatch] Notification sent, handle stored for click detection");
                let mut list = self.pending.lock().unwrap_or_else(|e| {
                    eprintln!("[claudewatch] Recovered poisoned mutex in MacNotifier::send");
                    e.into_inner()
                });
                enforce_pending_limit(&mut list, NotificationPoller::MAX_PENDING);
                list.push_back(PendingNotification {
                    session_id: session_id.to_string(),
                    pane_id: pane_id.map(|s| s.to_string()),
                    terminal_app: terminal_app.to_string(),
                    handle: Some(handle),
                });
                eprintln!("[claudewatch] Pending notifications: {}", list.len());
            }
            Err(e) => {
                eprintln!("[claudewatch] Failed to send notification: {:?}", e);
            }
        }
    }
}

/// No-op notifier for tests.
pub struct NoopNotifier;

impl Notifier for NoopNotifier {
    fn send(
        &self,
        _title: &str,
        _subtitle: Option<&str>,
        _message: &str,
        _session_id: &str,
        _pane_id: Option<&str>,
        _terminal_app: &str,
    ) {
    }
}

/// Function type for resolving tmux context from a pane ID.
/// Abstracted so tests can inject a fake instead of calling real tmux commands.
pub type TmuxResolver = Arc<dyn Fn(&str) -> Option<crate::tmux::TmuxContext> + Send + Sync>;

/// Shared application state
pub type AppState = Arc<Mutex<State>>;

pub struct State {
    pub sessions: HashMap<String, Session>,
    pub stale_candidates: HashSet<String>,
    pub notifier: Arc<dyn Notifier>,
    pub terminal_app: String,
    pub pending_list: PendingList,
    pub tmux_resolver: TmuxResolver,
    pub broadcast_tx: broadcast::Sender<StateEvent>,
    pub command_runner: Arc<dyn crate::tmux::CommandRunner>,
    pub app_activator: Arc<dyn crate::tmux::NativeAppActivator>,
}

impl Default for State {
    fn default() -> Self {
        let config_path = crate::settings::config_path();
        let terminal_app = crate::settings::get_terminal_app(&config_path, None);
        eprintln!(
            "[claudewatch] Config: terminal_app={:?}, config_path={:?}",
            terminal_app,
            config_path.display()
        );

        let poller = NotificationPoller::new();
        let pending = poller.pending_list();
        poller.spawn_polling_thread();
        let (broadcast_tx, _) = broadcast::channel(100);
        Self {
            sessions: HashMap::new(),
            stale_candidates: HashSet::new(),
            notifier: Arc::new(MacNotifier::new(pending.clone())),
            terminal_app,
            pending_list: pending,
            tmux_resolver: Arc::new(crate::tmux::resolve_tmux_context),
            broadcast_tx,
            command_runner: Arc::new(crate::tmux::RealCommandRunner),
            app_activator: Arc::new(crate::tmux::RealNativeAppActivator),
        }
    }
}

impl State {
    pub fn with_notifier(notifier: impl Notifier) -> Self {
        let (broadcast_tx, _) = broadcast::channel(100);
        Self {
            sessions: HashMap::new(),
            stale_candidates: HashSet::new(),
            notifier: Arc::new(notifier),
            terminal_app: "Terminal".to_string(),
            pending_list: Arc::new(Mutex::new(VecDeque::new())),
            tmux_resolver: Arc::new(|_| None),
            broadcast_tx,
            command_runner: Arc::new(crate::tmux::NoopCommandRunner),
            app_activator: Arc::new(crate::tmux::NoopNativeAppActivator),
        }
    }

    pub fn with_notifier_and_pending(notifier: impl Notifier, pending_list: PendingList) -> Self {
        let (broadcast_tx, _) = broadcast::channel(100);
        Self {
            sessions: HashMap::new(),
            stale_candidates: HashSet::new(),
            notifier: Arc::new(notifier),
            terminal_app: "Terminal".to_string(),
            pending_list,
            tmux_resolver: Arc::new(|_| None),
            broadcast_tx,
            command_runner: Arc::new(crate::tmux::NoopCommandRunner),
            app_activator: Arc::new(crate::tmux::NoopNativeAppActivator),
        }
    }

    /// Broadcast a state event. Ignores errors when there are no active receivers.
    pub fn broadcast(&self, event: StateEvent) {
        let _ = self.broadcast_tx.send(event);
    }
}

/// Remove all pending notifications for a given session_id from the list.
/// Returns the number of entries removed. Dropping entries with handles
/// dismisses the associated macOS notifications.
pub fn remove_pending_for_session(list: &mut VecDeque<PendingNotification>, session_id: &str) -> usize {
    let before = list.len();
    list.retain(|n| n.session_id != session_id);
    before - list.len()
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
